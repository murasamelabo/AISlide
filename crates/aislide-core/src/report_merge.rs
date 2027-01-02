//! What stays of the edits by hand where a changed section makes its slide anew. Each element is there three times: as the former report makes it (`was`), as somebody has left it (`own`) and as
//! the changed report makes it (`now`). Where the report draws the same as before, the one on the slide stays as it is. Where it says the same at another place or in another look, the words, the
//! cells and the points that somebody has written go there. Where it says something else, the report wins. What somebody has drawn always stays, and what somebody has taken off stays away as long
//! as the report says the same about it.
//!
//! A slide can have the arrangement of another design than the one that its report is drawn in, if somebody has put a design on it. Nothing tells there which text is which, so only what somebody
//! has drawn stays.
use crate::{
    design::{resolve_color, slide_theme, Theme},
    document::Document,
    fields::has_fields,
    line_ends::{authored, rejoined},
    model::{connects, element_list, Deck, Element, Slide, TextAlign},
    parts::{clearance::overlap, state::PartInstance},
    report::{designed, Arrangement, CompiledReport, ReportInput, Section},
    report_names::{self, kindred, Names, Side},
    report_reviews::{drawn, made, made_at_first, slide_of, start},
    report_sources::lines_now,
    report_update::{begins, counts, find, placeless, same, says, speaks, Edit, Former},
    restage::{close, fits, frame},
    rich_text::{bare, replace_text_content, shown, RunStyle},
    selection::{geometry_mut, set_frame},
    table_format::replace_cell_text,
};
use serde_json::Value;
use std::{cell::OnceCell, collections::{BTreeMap, BTreeSet}, slice::from_ref};

/// The edits that stay, by which their slides differ from the report, and those that are gone beside what `report_update` finds by itself. All is said about the elements in `told`.
/// `over` has what somebody has drawn or moved and what lies over something new now. Both name the slide and the element. `dressed` has what stays as somebody has left it, in the look of another
/// design: its slide and its ID there with the one that it has now.
#[derive(Default)]
pub(crate) struct Merged { pub(crate) dressed: BTreeMap<(String, String), String>, pub(crate) kept: Vec<Edit>, pub(crate) lost: Vec<Edit>, pub(crate) told: BTreeSet<(String, String)>, pub(crate) over: Vec<(String, String)> }

/// An earlier version of this program has set the body of some sections at other places. Where a slide to be made anew is set so, what its report makes of it (`was`) is taken in the way of the slide,
/// and so are the edits on it found. The slide keeps that way (`compiled`) as long as its body says the same and the design stays (`kept`).
pub(crate) fn as_set_before(document: &Document, sections: [&[Section]; 2], report: &ReportInput, former: &[Former<'_>], was: Option<&mut CompiledReport>, compiled: &mut CompiledReport, kept: bool) {
    let Some(was) = was else { return; };
    let arranged = |at: usize, made: &CompiledReport| slide_of(Some(made), &former[at].slide.id).is_none_or(|made_one| {
        let [own, made_one] = [former[at].slide, made_one].map(placeless);
        is_arranged(&own, &element_list(&own.elements), &Side::of(&made_one, &sections[0][at], &made.parts))
    });
    let others: Vec<(usize, usize)> = former.iter().enumerate().filter(|(at, former)| !former.stays && !arranged(*at, was)).filter_map(|(at, former)| Some((at, former.next?))).collect();
    if others.is_empty() { return; }
    let (Some(seen), now) = (made(document, Arrangement::Seen), OnceCell::new()) else { return; };
    for (at, next) in others.into_iter().filter(|(at, _)| arranged(*at, &seen)) {
        take(was, &seen, &former[at].slide.id);
        let [before, after] = [&sections[0][at], &sections[1][next]];
        if !kept || (before.layout, &before.body) != (after.layout, &after.body) { continue; }
        if let Some(now) = now.get_or_init(|| drawn(document, report, Arrangement::Seen)) { take(compiled, now, &former[at].slide.id); }
    }
}

/// Puts a slide of `from` with its parts in the place of the one with the same ID.
fn take(into: &mut CompiledReport, from: &CompiledReport, id: &str) {
    let Some((own, other)) = into.deck.slides.iter_mut().find(|slide| slide.id == id).zip(slide_of(Some(from), id)) else { return; };
    own.clone_from(other);
    into.parts.retain(|part| part.slide_id != id);
    into.parts.extend(from.parts.iter().filter(|part| part.slide_id == id).cloned());
}

/// Whether a slide is arranged as its report draws it (`was`): nothing on it that shows the report has a name that the report does not give, and no text says also what one says that is not there.
fn is_arranged(own: &Slide, listed: &[&Element], was: &Side<'_>) -> bool {
    let written: Vec<&Element> = listed.iter().copied().filter(|own| was.element(id(own)).is_some_and(|was| !same(own, was))).collect();
    let elsewhere = |element: &Element| speaks(element) && find(listed, id(element)).is_none() && says(&written, element);
    own.elements.iter().all(|own| was.element(id(own)).is_some() || !was.is_content(id(own))) && !was.slide.elements.iter().any(elsewhere)
}

/// Puts what stays of the edits on the slides of changed sections into `compiled`. `dressed`: the deck of the document in another design, if it comes to one,
/// which has another look for everything.
pub(crate) fn merge(document: &Document, sections: [&[Section]; 2], former: &[Former<'_>], made: Option<&CompiledReport>, compiled: &mut CompiledReport, dressed: Option<&Deck>) -> Merged {
    let (mut merged, usual, first) = (Merged::default(), Theme::default(), OnceCell::new());
    let first = |slide: &str, name: &str| find(&element_list(&slide_of(first.get_or_init(|| made_at_first(document)).as_ref(), slide)?.elements), name).cloned();
    let plain = document.deck.design.as_ref().is_none_or(crate::design_presets::is_plain);
    // Whether most of what does not follow a layout by itself stands somewhere else than the report puts it, for each slide that has something of that kind.
    let placed: Vec<Option<bool>> = former.iter().map(|former| {
        let frames = frames(former.slide, slide_of(made, &former.slide.id)?, |was| !matches!(was, Element::Text { format, .. } if format.placeholder.is_some()));
        (!frames.is_empty()).then(|| mostly_moved(&frames))
    }).collect();
    let slides = former;
    for (at, former) in slides.iter().enumerate().filter(|(_, former)| !former.stays) {
        let Some(next) = former.next else { continue; };
        // Nobody can tell what the report had made where it cannot be drawn any more. What somebody has drawn stays there as well.
        let was = slide_of(made, &former.slide.id).cloned().unwrap_or_else(|| Slide { elements: Vec::new(), ..former.slide.clone() });
        let made_parts = made.map_or(&[][..], |made| &made.parts);
        let [own, was, now] = [former.slide, &was, &compiled.deck.slides[next]].map(placeless);
        let dressed = dressed.map(|deck| placeless(&deck.slides[former.at]));
        let others = slides.iter().zip(&placed).enumerate().filter(|(other, (entry, _))| *other != at && entry.slide.layout_id == former.slide.layout_id);
        let others: Vec<bool> = others.filter_map(|(_, (_, moved))| *moved).collect();
        // Somebody who changes a layout does that to all slides that have it.
        let (moved, count) = (placed[at] == Some(true), others.iter().filter(|moved| **moved).count());
        let rearranged = moved && count > 1 && 2 * count > others.len();
        let (elements, own_ones) = {
            let names = Names::of(Side::of(&was, &sections[0][at], made_parts), Side::of(&now, &sections[1][next], &compiled.parts), None);
            let theme = slide_theme(&now, compiled.deck.design.as_ref()).unwrap_or(&usual);
            Join { own: &own, listed: element_list(&own.elements), names, parts: [&document.parts, made_parts, &compiled.parts], sections, at: [at, next], theme, first: &first, opened: document.origin.is_some(), dressed: dressed.as_ref(), rearranged, settled: !moved, tells: plain || designed(&own) }.slide(&mut merged)
        };
        let (there, slide): (BTreeSet<&str>, _) = (element_list(&elements).into_iter().map(id).collect(), &mut compiled.deck.slides[next]);
        if let Some(review) = &mut slide.review {
            review.accessibility.retain(|id, _| there.contains(id.as_str()));
            review.table_headers.retain(|id, _| there.contains(id.as_str()));
            review.reading_order.retain(|id| there.contains(id.as_str()));
        }
        if was.title == now.title && !was.elements.is_empty() { slide.title.clone_from(&own.title); }
        let top = |name: &str| elements.iter().any(|element| id(element) == name);
        compiled.parts.retain(|part| part.slide_id != own.id || top(&part.element_id) && !own_ones.contains(&part.element_id));
        compiled.parts.extend(document.parts.iter().filter(|part| part.slide_id == own.id && own_ones.contains(&part.element_id)).cloned());
        slide.elements = elements;
    }
    merged
}

fn id(element: &Element) -> &str { element.bounds().0 }

fn edges(element: &Element) -> [f64; 4] { let [x, y, width, height] = frame(element); [x, y, x + width, y + height] }

fn drawing(element: &Element) -> Option<Value> { serde_json::to_value(element).ok() }

/// The frames of the elements that a slide has from its report: where the report puts them, and where they are.
fn frames(own: &Slide, was: &Slide, counted: impl Fn(&Element) -> bool) -> Vec<[[f64; 4]; 2]> {
    was.elements.iter().filter(|was| counted(was)).filter_map(|was| Some([frame(was), frame(own.elements.iter().find(|own| id(own) == id(was))?)])).collect()
}

fn mostly_moved(frames: &[[[f64; 4]; 2]]) -> bool { 2 * frames.iter().filter(|[was, own]| !close(*was, *own)).count() > frames.len() }

/// Everything in these elements that says something.
fn speaking<'a>(elements: &[&'a Element]) -> Vec<&'a Element> { elements.iter().flat_map(|element| element_list(from_ref(*element))).filter(|element| speaks(element)).collect() }

/// Whether these elements say what this one does, which can be a group that somebody has taken apart.
fn alike(own: &[&Element], was: &Element) -> bool {
    let [own, was] = [speaking(own), speaking(&[was])];
    own.len() == was.len() && own.iter().zip(&was).all(|(own, was)| same(own, was))
}

/// What somebody has done to an element, and how that begins.
fn by_hand(own: &[&Element], was: &Element) -> (&'static str, String) {
    let [mine, had] = [speaking(own), speaking(&[was])];
    let missing = |element: &Element, list: &[&Element]| list.iter().all(|other| !same(element, other));
    let is_text = |element: &Element| matches!(element, Element::Text { .. } | Element::Shape { .. });
    if let Some(own) = mine.iter().find(|own| missing(own, &had)) { return (if is_text(was) && is_text(own) { "text" } else { "content" }, begins(own, Some(was))); }
    had.iter().find(|had| missing(had, &mine)).map_or_else(|| ("look", begins(was, None)), |had| ("removed", begins(had, None)))
}

/// The look of a text, whatever it says and wherever it stands.
fn look(element: &Element) -> Option<Value> {
    let mut plain = element.clone();
    let (id, x, y, width, height) = geometry_mut(&mut plain);
    id.clear();
    for side in [x, y, width, height] { *side = 0.0; }
    if let Element::Text { text, format, .. } | Element::Shape { text, format, .. } = &mut plain {
        text.clear();
        format.paragraphs.truncate(1);
        for paragraph in &mut format.paragraphs {
            paragraph.runs.truncate(1);
            for run in &mut paragraph.runs { run.text.clear(); run.style.language = None; }
        }
        if bare(&format.paragraphs) { format.paragraphs.clear(); }
    }
    drawing(&plain)
}

/// The color of a ground.
fn ground(element: &Element, theme: &Theme) -> Option<String> {
    match element { Element::Rect { fill, .. } | Element::Polygon { fill, .. } | Element::Shape { fill, .. } => Some(resolve_color(fill, Some(theme))), _ => None }
}

/// What a text wears, whatever it says: the different styles of its words with the side on which their lines stand, its link and its ground.
#[derive(Default)]
struct Worn { styles: Vec<(RunStyle, TextAlign)>, link: Option<String>, ground: Option<String> }

impl Worn {
    fn of(element: &Element, theme: &Theme) -> Self {
        let (Element::Text { text, font_size, color, bold, format, .. } | Element::Shape { text, font_size, color, bold, format, .. }) = element else { return Self { ground: ground(element, theme), ..Self::default() }; };
        let mut worn = Self { styles: Vec::new(), link: format.hyperlink.clone(), ground: ground(element, theme) };
        for line in shown(text, format) {
            for run in line.runs.iter().filter(|run| !run.text.trim().is_empty()) {
                let mut style = RunStyle::frame(*font_size, color, *bold, format);
                style.overlay(&run.style);
                (style.language, style.alternative_language) = (None, None);
                style.color = style.color.map(|color| resolve_color(&color, Some(theme)));
                let style = (style, line.alignment.unwrap_or(format.alignment));
                if !worn.has(&style) { worn.styles.push(style); }
            }
        }
        worn
    }

    /// A file keeps sizes in other units.
    fn is_same((own, side): &(RunStyle, TextAlign), (had, other): &(RunStyle, TextAlign)) -> bool {
        let unsized_style = |style: &RunStyle| RunStyle { font_size: None, ..style.clone() };
        side == other && own.font_size.zip(had.font_size).is_none_or(|(own, had)| (own - had).abs() <= 0.6) && unsized_style(own) == unsized_style(had)
    }

    fn has(&self, style: &(RunStyle, TextAlign)) -> bool { self.styles.iter().any(|own| Self::is_same(own, style)) }

    /// Whether the other one wears something that this one does not.
    fn lacks(&self, other: &Self) -> bool { self.link != other.link || self.ground != other.ground || other.styles.iter().any(|style| !self.has(style)) }

    /// Whether somebody has given a text that wears this the look of the other one.
    fn turns_into(&self, other: &Self) -> bool { self.lacks(other) || !self.styles.first().zip(other.styles.first()).is_none_or(|(own, other)| Self::is_same(own, other)) }
}

/// Whether a picture shows another part of itself.
fn cropped(own: &Element, was: &Element) -> bool {
    let cut = |element: &Element| match element { Element::Picture { crop, .. } => [crop.left, crop.top, crop.right, crop.bottom], _ => [0.0; 4] };
    cut(own).iter().zip(cut(was)).any(|(own, had)| (own - had).abs() > 0.001)
}

/// Where an edit that somebody has made at one place of a table or a chart goes: `had` is what the report has made there, and `now` what the changed one has there. The text of an edit that is gone
/// is the error. Nothing is to be done where the changed report says the same.
fn put<T: PartialEq + ToString>(own: &T, had: &T, now: Option<&T>) -> Result<bool, String> {
    match now { Some(now) if now == own => Ok(false), Some(now) if now == had => Ok(true), _ => Err(own.to_string()) }
}

/// One slide of a changed section. `parts` are the managed parts on the slide as it is, as its report makes it and as the changed one does, and `at` is the place of the section in both reports.
/// `rearranged`: here and on the other slides of its layout most stands somewhere else than their report puts it. `settled`: on this slide most stands where the report puts it. `tells`: the report
/// is drawn in the look of the slide, so that another color there is an edit. A design that somebody has put on a slide without one changes the look and leaves everything at its place. `first` gives
/// an element of a slide as the preset of the design itself draws it. `dressed` is the slide as it is in another design, if it comes to one.
struct Join<'a> { own: &'a Slide, listed: Vec<&'a Element>, names: Names<'a>, parts: [&'a [PartInstance]; 3], sections: [&'a [Section]; 2], at: [usize; 2], theme: &'a Theme, first: &'a dyn Fn(&str, &str) -> Option<Element>, opened: bool, dressed: Option<&'a Slide>, rearranged: bool, settled: bool, tells: bool }

impl Join<'_> {
    /// The elements of the new slide, and the names of those that are there as somebody has left them.
    fn slide(&self, merged: &mut Merged) -> (Vec<Element>, BTreeSet<String>) {
        let (was, now) = (&self.names.was, &self.names.now);
        let mut places: Vec<Vec<Element>> = now.slide.elements.iter().map(|element| vec![element.clone()]).collect();
        let mut own_ones = BTreeSet::new();
        if is_arranged(self.own, &self.listed, was) {
            let loose = self.is_loose();
            for element in &was.slide.elements { self.element(element, loose, &mut places, &mut own_ones, merged); }
        } else {
            // A card that says the same in other texts is no edit.
            let own = Side::of(self.own, &self.sections[0][self.at[0]], self.parts[0]);
            let told = |element: &Element| { let name = own.own(id(element)); own.told(name) == was.told(name) && !was.told(name).is_empty() };
            merged.told.extend(self.listed.iter().filter(|element| told(element)).map(|element| (self.own.id.clone(), id(element).to_owned())));
        }
        let mut all: Vec<Element> = places.into_iter().flatten().collect();
        for (at, own) in self.own.elements.iter().enumerate().filter(|(_, own)| was.is_drawn(own, self.settled)) {
            let taken = |name: &str| element_list(&all).into_iter().any(|element| id(element) == name);
            if element_list(from_ref(own)).into_iter().any(|own| taken(id(own))) {
                if taken(id(own)) && !speaks(own) { merged.lost.push(self.edit(own, "added", begins(own, None))); }
                continue;
            }
            // What it stands behind can have another name in another design.
            let next = |before: &Element| self.names.next(id(before)).map_or_else(|| id(before).to_owned(), |(next, _)| id(next).to_owned());
            // Where nobody knows what the report had made, it stands over all or behind all.
            let over = was.slide.elements.is_empty() && 2 * at >= self.own.elements.len();
            let behind = self.own.elements[..at].iter().rev().find_map(|before| { let next = next(before); all.iter().position(|element| id(element) == next) }).map_or(if over { all.len() } else { 0 }, |place| place + 1);
            all.insert(behind, self.left(own, id(own), merged));
            own_ones.insert(id(own).to_owned());
        }
        // An arrow has no end any more where the box is gone that it led to.
        for at in 0..all.len() {
            let Element::Connector { id, start, end, .. } = &all[at] else { continue; };
            let [starts, ends] = [start, end].map(|end| end.as_ref().is_none_or(|end| connects(&all, id, end)));
            if let Element::Connector { start, end, .. } = &mut all[at] { if !starts { *start = None; } if !ends { *end = None; } }
        }
        for (at, element) in all.iter().enumerate() {
            let (own, given) = (find(&self.listed, id(element)), now.element(id(element)));
            if given.map_or(!own_ones.contains(id(element)), |given| close(frame(element), frame(given))) { continue; }
            // What stood there before in the same way is nothing new. A box without words covers only what is drawn before it.
            let covers = |(place, other): (usize, &Element)| place != at && (place < at || speaks(element)) && now.element(id(other)).is_some() && (speaks(other) || matches!(other, Element::Group { .. })) && overlap(edges(element), edges(other))
                && !own.zip(find(&self.listed, id(other))).is_some_and(|(own, other)| overlap(edges(own), edges(other)));
            if all.iter().enumerate().any(covers) { merged.over.push((self.own.id.clone(), id(element).to_owned())); }
        }
        (all, own_ones)
    }

    /// An element that stays as somebody has left it, in the look of the design that its slide gets, under the ID that it has now.
    fn left(&self, own: &Element, now: &str, merged: &mut Merged) -> Element {
        let dressed = self.dressed.and_then(|slide| slide.elements.iter().find(|element| id(element) == id(own)));
        if dressed.is_some() { merged.dressed.insert((self.own.id.clone(), id(own).to_owned()), now.to_owned()); }
        dressed.unwrap_or(own).clone()
    }

    fn edit(&self, element: &Element, what: &'static str, was: String) -> Edit { Edit { slide_id: self.own.id.clone(), element_id: Some(id(element).to_owned()), what, was } }

    /// Whether a design that somebody has put on the slide, or another layout, has put most elements somewhere else than the report does. Then no place on it and no look is an edit. Where all have
    /// the size that they have from the report, somebody has moved them by hand.
    fn is_loose(&self) -> bool {
        let (frames, size) = (frames(self.own, self.names.was.slide, |_| true), |[_, _, width, height]: [f64; 4]| [0.0, 0.0, width, height]);
        self.rearranged || mostly_moved(&frames) && frames.iter().any(|[was, own]| !close(size(*was), size(*own)))
    }

    /// Whether the changed report has the same for an element. The titles in the data of a part are part of what the report says. Any other title comes from the section.
    fn is_same(&self, was: &Element, now: &Element) -> bool {
        if !matches!(was, Element::Group { .. }) { return same(was, now); }
        let [_, made, compiled] = self.records(was, now);
        self.names.is_same(was, &self.names.now, now) && made.zip(compiled).is_none_or(|(made, compiled)| made.spec.data.titles().is_none() || report_names::titled_alike(&made.spec, &compiled.spec))
    }

    /// Whether the changed report says about the item of an element, or about an element without one, what it said before.
    fn says_as_before(&self, was: &Element) -> bool {
        let (names, own) = (&self.names, self.names.was.own(id(was)));
        names.was.told(own) == names.now.told(own) && names.was.unit(id(was)).into_iter().filter(|was| !counts(&self.own.id, was)).all(|was| names.next(id(was)).is_none_or(|(now, _)| self.is_same(was, now)))
    }

    /// Whether everything that shows the item of an element stands where it stood before. What somebody has moved stays there only then, for a card moves as a whole.
    fn stands(&self, was: &Element, now: &Element) -> bool {
        let unit = self.names.was.unit(id(was));
        self.names.now.unit(id(now)).len() == unit.len() && unit.into_iter().all(|was| self.names.next(id(was)).is_some_and(|(now, _)| close(frame(was), frame(now))))
    }

    /// The managed parts under the name of this element: on the slide as it is, as its report makes it and as the changed one does.
    fn records(&self, was: &Element, now: &Element) -> [Option<&PartInstance>; 3] {
        let [own, made, compiled] = self.parts;
        [(own, was), (made, was), (compiled, now)].map(|(parts, element)| parts.iter().find(|part| part.slide_id == self.own.id && part.element_id == id(element)))
    }

    /// How the title begins, or else the subtitle, that somebody has given a part, or taken from it. No text of the slide has to show it.
    fn retitled([own, made, _]: [Option<&PartInstance>; 3]) -> Option<String> {
        let (own, made) = own.zip(made).map(|(own, made)| (&own.spec, &made.spec)).filter(|(own, made)| own.preset == made.preset)?;
        let (own, made) = [(&own.title, &made.title), (&own.subtitle, &made.subtitle)].into_iter().find(|(own, made)| own.trim() != made.trim())?;
        Some(start(if own.trim().is_empty() { made } else { own }))
    }

    /// Settles one element that the former report has made. `loose`: no place and no look on the slide says anything.
    fn element(&self, was: &Element, loose: bool, places: &mut [Vec<Element>], own_ones: &mut BTreeSet<String>, merged: &mut Merged) {
        let names = &self.names;
        let Some((now, named)) = names.next(id(was)) else { return; };
        let Some(at) = names.now.slide.elements.iter().position(|element| id(element) == id(now)) else { return; };
        let ids: BTreeSet<&str> = element_list(from_ref(was)).into_iter().map(id).collect();
        if !self.listed.iter().any(|own| ids.contains(id(own))) {
            let gone = |unit: &[&Element]| unit.iter().all(|was| find(&self.listed, id(was)).is_none());
            // What leads to a card goes and comes with it.
            let mut ends = names.was.ends(id(was));
            ends.retain(|unit| gone(unit));
            if !self.says_as_before(was) || ends.iter().flatten().any(|end| !self.says_as_before(end)) { return; }
            // A card that somebody has taken off stays away with all that the changed report has for it. A ground or a line alone can also be one that another design does not draw.
            let (unit, silent) = (names.was.unit(id(was)), speaking(&[was]).is_empty());
            let whole_item = gone(&unit) && !speaking(&unit).is_empty();
            if !whole_item && silent && ends.is_empty() && (loose || !named) { return; }
            let away = if whole_item { names.now.unit(id(now)) } else { vec![now] };
            for (place, element) in places.iter_mut().zip(&names.now.slide.elements) { if find(&away, id(element)).is_some() { place.clear(); } }
            if !counts(&self.own.id, was) && !silent { merged.kept.push(self.edit(was, "removed", begins(was, None))); }
            merged.told.extend(ids.into_iter().map(|id| (self.own.id.clone(), id.to_owned())));
            return;
        }
        let pieces: Vec<&Element> = self.own.elements.iter().filter(|own| ids.contains(id(own))).collect();
        let (own, top) = (find(&self.listed, id(was)), find(&pieces, id(was)));
        let mine: Vec<&Element> = if pieces.is_empty() { own.into_iter().collect() } else { pieces.clone() };
        let (said, content) = (alike(&mine, was), self.is_same(was, now));
        let shifted = top.is_some_and(|own| !close(frame(own), frame(was)));
        let stands = !loose && self.stands(was, now);
        let records = self.records(was, now);
        let (retitled, redrawn) = (Self::retitled(records), records[1].is_some_and(|made| records[0].is_none_or(|own| own.edited() || own.spec.preset == made.spec.preset && !report_names::alike(&own.spec, &made.spec))));
        // What nobody can put into the new element piece by piece: it stays as a whole, or not at all.
        let whole = match (own, was) {
            (_, Element::Group { .. }) => !said || pieces.len() != 1 || top.is_none() || redrawn || retitled.is_some(),
            (Some(own), _) if !kindred(own, was) => true,
            (Some(Element::Table { rows, .. }), Element::Table { rows: had, .. }) => rows.len() != had.len() || rows.iter().zip(had).any(|(row, had)| row.len() != had.len()),
            (Some(Element::Chart { kind, categories, series, .. }), Element::Chart { kind: other, categories: names, series: had, .. }) => kind != other || categories.len() != names.len() || series.len() != had.len(),
            (Some(Element::Picture { .. }), _) => !said,
            _ => false,
        };
        // An icon and a diagram that nobody has changed take the colors that the design has by now.
        let recolored = match (own, was) {
            (Some(Element::Picture { base64, .. }), Element::Picture { base64: had, .. }) => said && base64 != had,
            (_, Element::Group { .. }) => !whole && records[1].is_some(),
            _ => false,
        };
        let drawn_alike = || content && self.dressed.is_none() && !loose && !recolored && (!shifted || stands) && drawing(was) == drawing(now);
        let renamed = id(was) != id(now);
        if !pieces.is_empty() && (drawn_alike() || whole && content && !(renamed && matches!(was, Element::Group { .. }))) {
            // Another picture on a slide that opens, divides or closes the deck goes along to the place that the report has for one now.
            let goes = (loose || !shifted && !close(frame(was), frame(now))) && crate::stage_picture::is_picture(was);
            places[at] = pieces.iter().map(|own| {
                let mut own = if goes { (*own).clone() } else { self.left(own, if renamed { id(now) } else { id(own) }, merged) };
                if renamed { id(now).clone_into(geometry_mut(&mut own).0); }
                if goes { crate::stage_picture::put(&mut own, was, now); }
                own
            }).collect();
            own_ones.extend(places[at].iter().map(|own| id(own).to_owned()));
            if (whole || !said) && !mine.iter().any(|own| counts(&self.own.id, own)) {
                let (what, begin) = retitled.filter(|_| said && !redrawn).map_or_else(|| by_hand(&mine, was), |title| ("content", title));
                merged.kept.push(self.edit(now, what, begin));
            }
            return;
        }
        let mut lost_look = !loose && shifted && !stands;
        if whole {
            let arrived = || records[0].zip(records[2]).is_some_and(|(own, now)| !own.stale && report_names::alike(&own.spec, &now.spec));
            lost_look = said && !pieces.is_empty() && (redrawn || lost_look || retitled.is_none()) && !arrived();
            let gone = |_: &String| !pieces.is_empty() && !records[0].zip(records[2]).is_some_and(|(own, now)| report_names::titled_alike(&own.spec, &now.spec));
            merged.lost.extend(retitled.filter(gone).map(|title| self.edit(was, "content", title)));
        } else if let Some(own) = own {
            let mut next = now.clone();
            let (styled, mut placed) = (top.is_some() && !loose, shifted && stands);
            match now {
                Element::Text { .. } | Element::Shape { .. } => {
                    let (text, stays, worn) = self.text([own, was, now], styled, placed);
                    next = text;
                    lost_look |= worn;
                    if stays { let (what, begin) = by_hand(&mine, was); merged.kept.push(self.edit(now, what, begin)); }
                }
                Element::Table { .. } | Element::Chart { .. } => {
                    let (merged_one, stay, gone) = self.cells([own, was, now], content);
                    next = merged_one;
                    merged.told.insert((self.own.id.clone(), id(was).to_owned()));
                    merged.kept.extend(stay.into_iter().map(|value| self.edit(now, "content", value)));
                    merged.lost.extend(gone.into_iter().map(|value| self.edit(was, "content", value)));
                }
                Element::Picture { .. } => {
                    let cropped = styled && cropped(own, was);
                    if let (true, Element::Picture { crop: own, visual: worn, .. }, Element::Picture { crop, visual, .. }) = (styled && stands && content, own, &mut next) {
                        if was.visual() == now.visual() { visual.clone_from(worn); }
                        if cropped { crop.clone_from(own); }
                    } else if cropped {
                        // Another picture, or another place: a frame that was cut to a part of the former one would squeeze it.
                        (lost_look, placed) = (true, false);
                    }
                }
                _ => {}
            }
            if styled && !speaks(was) && ground(own, self.theme) != ground(was, self.theme) {
                match (own, &mut next) {
                    (Element::Rect { fill: own, .. } | Element::Polygon { fill: own, .. } | Element::Shape { fill: own, .. }, Element::Rect { fill, .. } | Element::Polygon { fill, .. } | Element::Shape { fill, .. }) if look(was) == look(now) => fill.clone_from(own),
                    _ => lost_look |= self.tells,
                }
            }
            if placed && !matches!(now, Element::Text { .. } | Element::Shape { .. } | Element::Connector { .. }) { set_frame(&mut next, frame(own), self.opened); }
            places[at] = vec![next];
        }
        if !lost_look || matches!(was, Element::Connector { .. }) || !whole && own.is_some_and(|own| self.is_as_at_first(own)) { return; }
        // Somebody has moved a card, not each of its pieces.
        let first = names.was.unit(id(was)).into_iter().find(|was| speaks(was)).unwrap_or(was);
        let edit = self.edit(first, "look", begins(first, None));
        if !merged.lost.iter().any(|other| other.what == edit.what && other.slide_id == edit.slide_id && other.element_id == edit.element_id) { merged.lost.push(edit); }
    }

    /// Whether an element looks as the preset itself draws it. Then nobody has touched it, but the design has been changed since.
    fn is_as_at_first(&self, own: &Element) -> bool {
        (self.first)(&self.own.id, id(own)).is_some_and(|first| close(frame(own), frame(&first)) && !cropped(own, &first) && !Worn::of(&first, self.theme).turns_into(&Worn::of(own, self.theme)))
    }

    /// A text of the changed report with what stays of the edits: the words where the report says the same, the size and the color where it has the same look (if `styled`), and the place where it has
    /// the same one (if `placed`), as long as the text has room. Tells whether the words are those of somebody, and whether their look or their place is gone.
    fn text(&self, [own, was, now]: [&Element; 3], styled: bool, placed: bool) -> (Element, bool, bool) {
        let words = !has_fields(own) && !same(own, was) && same(was, now);
        let [mine, had] = [own, was].map(|element| Worn::of(element, self.theme));
        let turned = styled && speaks(own) && speaks(was) && had.turns_into(&mine);
        let same_look = turned && look(was) == look(now);
        for (looks, stands) in [(same_look, placed), (false, false)] {
            let mut next = if looks { own.clone() } else { now.clone() };
            id(now).clone_into(geometry_mut(&mut next).0);
            let place = frame(if stands { own } else { now });
            if place != frame(&next) { set_frame(&mut next, place, self.opened); }
            let set = if words || looks { replace_text_content(rejoined(&next), authored(if words { own } else { now })).ok() } else { Some(next) };
            if let Some(next) = set.filter(|next| !(words || looks || stands) || fits(next, self.theme).unwrap_or(true)) {
                let gone = turned && self.tells && (!looks || Worn::of(&next, self.theme).lacks(&mine));
                return (next, words, placed && !stands || gone);
            }
        }
        (now.clone(), false, placed || turned && self.tells)
    }

    /// A table or a chart of the changed report with the cells or the points that somebody has written where the report says there what it said before, those that are in it and those that are gone.
    fn cells(&self, [own, was, now]: [&Element; 3], content: bool) -> (Element, Vec<String>, Vec<String>) {
        let (mut next, mut stay, mut gone) = (now.clone(), Vec::new(), Vec::new());
        let lines = if content { None } else { Some(lines_now(self.sections[0], self.sections[1], self.at, was).unwrap_or_default()) };
        let to = |axis: usize, line: usize| lines.as_ref().map_or(Some(line), |lines| lines[axis].get(line).copied().flatten());
        match (own, was) {
            (Element::Table { rows, .. }, Element::Table { rows: had, .. }) => {
                for (row, (cells, had)) in rows.iter().zip(had).enumerate() {
                    for (column, (cell, had)) in cells.iter().zip(had).enumerate().filter(|(_, (cell, had))| cell != had) {
                        let place = to(0, row).zip(to(1, column));
                        let written = put(cell, had, place.and_then(|(row, column)| match &next { Element::Table { rows, .. } => rows.get(row)?.get(column), _ => None })).and_then(|differs| {
                            let Some((row, column)) = place.filter(|_| differs) else { return Ok(false); };
                            next = replace_cell_text(next.clone(), row, column, cell.clone()).ok().filter(|next| fits(next, self.theme).unwrap_or(true)).ok_or_else(|| cell.clone())?;
                            Ok(true)
                        });
                        match written { Ok(true) => stay.push(cell.clone()), Ok(false) => {} Err(cell) => gone.push(cell) }
                    }
                }
            }
            (Element::Chart { categories, series, .. }, Element::Chart { categories: names, series: had, .. }) => {
                let Element::Chart { categories: now_names, series: now_series, .. } = &mut next else { return (next, stay, gone); };
                fn set<T: PartialEq + ToString + Clone>(own: &T, had: &T, now: Option<&mut T>, stay: &mut Vec<String>, gone: &mut Vec<String>) {
                    if own == had { return; }
                    match put(own, had, now.as_deref()) { Ok(true) => if let Some(now) = now { now.clone_from(own); stay.push(own.to_string()); }, Ok(false) => {} Err(own) => gone.push(own) }
                }
                for (at, (own, had)) in categories.iter().zip(names).enumerate() { set(own, had, to(0, at).and_then(|at| now_names.get_mut(at)), &mut stay, &mut gone); }
                for (column, (own, had)) in series.iter().zip(had).enumerate() {
                    let mut now = to(1, column).and_then(|column| now_series.get_mut(column));
                    set(&own.name, &had.name, now.as_deref_mut().map(|now| &mut now.name), &mut stay, &mut gone);
                    for (row, (own, had)) in own.values.iter().zip(&had.values).enumerate() { set(own, had, to(0, row).and_then(|row| now.as_deref_mut()?.values.get_mut(row)), &mut stay, &mut gone); }
                }
            }
            _ => {}
        }
        (next, stay, gone)
    }
}
