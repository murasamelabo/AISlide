//! What people have set on the slides of a report beside the elements, when these slides are made anew: comments, descriptions, the headers of a table and
//! the reading order. A comment stays on its slide and a setting goes with the name of its element (`report_names`), and the caller is told what has no place any more.
use crate::{document::Document, model::{element_list, Deck, Element, Issue, Slide}, parts::state::{declared_headers, PartInstance}, report::{compile_like, compile_report, designed_name, CompiledReport, Section}, report_names::{Names, Side}, report_pictures::stated, report_titles::other_words, review::{ElementAccessibility, SlideReview}};
use std::collections::{BTreeMap, BTreeSet};

/// The slides of a document as its report makes them, which tells what somebody has changed or drawn there. All designs name the same things alike, but a deck that was made without a design has
/// other names in the frame, also when it has got one since. There is nothing where no caller has `asked` and nothing is set on a slide or linked to a file, or where the report cannot be compiled any more.
pub(crate) fn made(document: &Document, asked: bool) -> Option<CompiledReport> {
    let asks = |slide: &Slide| slide.review.as_ref().is_some_and(|review| !review.accessibility.is_empty() || !review.reading_order.is_empty()) || element_list(&slide.elements).iter().any(|element| matches!(element, Element::Picture { .. }));
    if !asked && document.bindings.is_empty() && !document.deck.slides.iter().any(asks) { return None; }
    let mut report = document.report.clone()?;
    crate::report_pictures::restore(&mut report, document).ok()?;
    let designed = |slide: &Slide| element_list(&slide.elements).iter().any(|element| designed_name(&slide.id, element.bounds().0).is_some_and(|own| !own.contains('.')));
    if document.deck.slides.iter().any(designed) { return compile_like(&report, &document.deck, None).ok(); }
    let mut compiled = compile_report(&report).ok()?;
    // Its slides can have a date, a footer or a number that was switched on for the deck since.
    let own = std::mem::replace(&mut compiled.deck.design, document.deck.design.clone());
    let slides = 0..compiled.deck.slides.len();
    crate::fields::complete(&mut compiled.deck, slides, |_, template| crate::fields::shows(&document.deck, template), true).ok()?;
    compiled.deck.design = own;
    Some(compiled)
}

/// The pictures of a slide by their ID, each with its description and its bytes. A description stands in the element itself, and not among the settings.
fn pictures(slide: &Slide) -> BTreeMap<&str, [&str; 2]> {
    element_list(&slide.elements).into_iter().filter_map(|element| match element { Element::Picture { id, alt, base64, .. } => Some((id.as_str(), [alt.as_str(), base64.as_str()])), _ => None }).collect()
}

/// The start of a text on one line.
fn start(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut start: String = text.chars().take(60).collect();
    if start.len() < text.len() { start.push('…'); }
    start
}

/// A slide by its number and its title, of which the start is enough. Behind ten others the number has to do.
fn entitled(index: usize, title: &str, others: usize) -> String {
    let start = start(title);
    if start.is_empty() || others > 9 { format!("slide {}", index + 1) } else { format!("slide {} \"{start}\"", index + 1) }
}

/// Words behind the ID of an element that is gone, for its ID says nothing to somebody who has only the changed slides.
fn known_by(before: &str, words: Option<&str>) -> String { words.map(start).filter(|start| !start.is_empty()).map(|start| format!(" ({before}\"{start}\")")).unwrap_or_default() }

/// The first words that an element shows.
fn shown(element: &Element) -> Option<&str> {
    let speaks = |text: &&str| !text.trim().is_empty();
    match element {
        Element::Text { text, .. } | Element::Shape { text, .. } => Some(text.as_str()).filter(speaks),
        Element::Table { rows, .. } => rows.iter().flatten().map(String::as_str).find(speaks),
        Element::Chart { categories, series, .. } => series.iter().map(|series| series.name.as_str()).chain(categories.iter().map(String::as_str)).find(speaks),
        Element::Group { children, .. } => element_list(children).into_iter().find_map(shown),
        _ => None,
    }
}

fn describe(elements: &mut [Element], id: &str, words: &str) {
    for element in elements {
        match element {
            Element::Picture { id: own, alt, .. } if own == id => *alt = words.to_owned(),
            Element::Group { children, .. } => describe(children, id, words),
            _ => {}
        }
    }
}

/// A slide and, by the ID that each element had before, the element where a comment on it belongs now. Several can have come to one, as what stood in a diagram comes to the diagram itself, so
/// the way back is one of its own.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Successor { pub slide_id: String, pub elements: BTreeMap<String, String> }

/// The slide at the place `old` of a document, which looked like `made` when it was made from its section, and the slide at the place `new` that the changed report has for that section.
fn names<'a>(Document { deck, parts, .. }: &'a Document, made: Option<&'a CompiledReport>, before: &[Section], report: &[Section], compiled: &'a CompiledReport, [old, new]: [usize; 2]) -> Names<'a> {
    let made = made.and_then(|made| Some(Side::of(made.deck.slides.get(old)?, &before[old], &made.parts)));
    Names::of(Side::of(&deck.slides[old], &before[old], parts), Side::of(&compiled.deck.slides[new], &report[new], &compiled.parts), made)
}

/// The slide with this ID, which the section with the same one has made.
fn side<'a>(deck: &'a Deck, parts: &'a [PartInstance], report: &[Section], id: &str) -> Option<Side<'a>> {
    Some(Side::of(deck.slides.iter().find(|slide| slide.id == id)?, report.iter().find(|section| section.id == id)?, parts))
}

/// Which slide of the document `to` each one of the document `from` is, and where a comment on each of its elements belongs there: over a change of the report, over the undo of one or over its
/// redo. `made` is the first document as its report makes it. A slide whose section is not there has nothing.
pub(crate) fn successors(from: &Document, to: &Document, made: Option<&CompiledReport>) -> BTreeMap<String, Option<Successor>> {
    let [before, after] = [from, to].map(|document| document.report.as_ref().map(|report| report.sections.as_slice()).unwrap_or_default());
    from.deck.slides.iter().map(|slide| {
        let id = slide.id.as_str();
        let found = side(&from.deck, &from.parts, before, id).zip(side(&to.deck, &to.parts, after, id)).map(|(was, now)| {
            let names = Names::of(was, now, made.and_then(|made| side(&made.deck, &made.parts, before, id)));
            let place = |element: &Element| { let id = element.bounds().0; Some((id.to_owned(), names.place_of(id)?.bounds().0.to_owned())) };
            Successor { slide_id: id.to_owned(), elements: element_list(&slide.elements).into_iter().filter_map(place).collect() }
        });
        (id.to_owned(), found)
    }).collect()
}

/// Takes over what people have set on the slides of a document, which were made from the sections `before` and looked like `made` then: it goes to the slides
/// that were made from `report`, and a warning says what has no place there any more. `slides` tells which one of them each slide is. Where a slide has another
/// title by now, somebody has to see whether its comments are still about it, so these are named as well.
pub(crate) fn carry(document: &Document, made: Option<&CompiledReport>, before: &[Section], report: &[Section], compiled: &mut CompiledReport, slides: &[Option<usize>]) {
    let Document { deck, parts, .. } = document;
    let quiet = |slide: &Slide| slide.review.is_none() && pictures(slide).is_empty();
    let nothing = SlideReview::default();
    let (mut gone, mut moved, mut lost) = (Vec::new(), Vec::new(), Vec::new());
    for (old, slide) in deck.slides.iter().enumerate().filter(|(_, slide)| !quiet(slide)) {
        let review = slide.review.as_ref().unwrap_or(&nothing);
        let next = slides.get(old).copied().flatten();
        let names = next.map(|new| names(document, made, before, report, compiled, [old, new]));
        // Where an element is now, and where it is if what is set on it still holds there.
        let now = |id: &str| Some(names.as_ref()?.next(id)?.0.bounds().0.to_owned());
        let kept = |id: &str, set: &ElementAccessibility| Some(names.as_ref()?.keeps(id, set)?.bounds().0.to_owned());
        let mut own = next.and_then(|new| compiled.deck.slides[new].review.clone()).unwrap_or_default();
        let place = format!("on slide {}", old + 1);
        let (mut descriptions, mut order, mut undescribed) = (Vec::new(), Vec::new(), BTreeSet::new());
        let (known, given) = (pictures(slide), next.map(|new| pictures(&compiled.deck.slides[new])).unwrap_or_default());
        let said = |base64: &str| before.get(old).map(|section| stated(section, base64)).unwrap_or_default();
        // What the report says about a picture by now is a later word than what was set on the slide, unless it said that before.
        let reworded = |new: usize, id: &str, base64: &str| {
            let (was, given) = (said(base64), given.get(id).map(|[given, _]| *given).unwrap_or_default());
            was != stated(&report[new], base64) && was.iter().all(|(alt, _)| alt != given)
        };
        // Words that the report had for a picture nobody has set on the slide: what the changed report has for it stands there already.
        let set = |words: &str, said: &BTreeSet<(String, bool)>| said.iter().all(|(alt, _)| alt.trim() != words.trim());
        let own_words = |words: &str, said: &BTreeSet<(String, bool)>| !words.trim().is_empty() && set(words, said);
        for (id, [words, base64]) in &known {
            match kept(id, &Default::default()).zip(next) {
                Some((id, new)) => {
                    let has = given.get(id.as_str()).is_some_and(|[given, _]| given == words);
                    if !has && set(words, &said(base64)) && !reworded(new, &id, base64) { descriptions.push((id, (*words).to_owned())); }
                }
                // A picture that is not from the report was put on the slide by hand, and goes with the other edits.
                None => { let said = said(base64); if !said.is_empty() && own_words(words, &said) { undescribed.insert(*id); } }
            }
        }
        own.comments.clone_from(&review.comments);
        own.modern_threads.clone_from(&review.modern_threads);
        let count = review.comments.len() + review.modern_threads.as_ref().map_or(0, Vec::len);
        if count > 0 {
            let (title, comments) = (before.get(old).map_or("", |section| section.title.as_str()), format!("{count} comment{}", if count == 1 { "" } else { "s" }));
            match next.map(|new| (new, report[new].title.as_str())) {
                // A title with the date or the number of the next report is the same one.
                Some((new, now)) if other_words(title, now) => moved.push(format!("{comments} from {} to {}", entitled(old, title, moved.len()), entitled(new, now, moved.len()))),
                Some(_) => {}
                None => gone.push(format!("{comments} on {}", entitled(old, title, gone.len()))),
            }
        }
        // What the core has written itself it writes again.
        let declared = |id: &str| parts.iter().filter(|part| part.slide_id == slide.id).find(|part| {
            slide.elements.iter().find(|element| element.bounds().0 == part.element_id).is_some_and(|part| element_list(std::slice::from_ref(part)).iter().any(|element| element.bounds().0 == id))
        }).and_then(|part| declared_headers(&part.spec));
        for (id, headers) in review.table_headers.iter().filter(|(id, headers)| declared(id) != Some(**headers)) {
            match now(id) { Some(id) => { own.table_headers.insert(id, *headers); } None => lost.push(format!("the headers of the table {id} {place}")) }
        }
        // Whether somebody has marked an element, or taken its mark away. The report has marked some of its pictures itself, and does so again.
        let as_made = made.and_then(|made| made.deck.slides.get(old));
        let own_marks = as_made.and_then(|slide| slide.review.as_ref()).map(|review| &review.accessibility);
        let marked_by_hand = |id: &str, decorative: bool| match as_made.filter(|slide| element_list(&slide.elements).iter().any(|element| element.bounds().0 == id)) {
            Some(slide) => decorative != slide.review.as_ref().and_then(|review| review.accessibility.get(id)).is_some_and(|given| given.decorative == Some(true)),
            None => decorative && known.get(id).is_none_or(|[_, base64]| { let said = said(base64); !said.is_empty() && said.iter().all(|(alt, decorative)| !decorative && !alt.trim().is_empty()) }),
        };
        let card = |id: &str| match Side::of(slide, &before[old], parts).beside(id) {
            Some(words) => known_by("beside ", Some(words)),
            None => known_by("", element_list(&slide.elements).into_iter().find(|element| element.bounds().0 == id).and_then(shown)),
        };
        // What still has its name comes first: something else can have come to the same element in another arrangement.
        let (same, others): (Vec<_>, Vec<_>) = review.accessibility.iter().filter(|(id, metadata)| !metadata.generated && own_marks.and_then(|marks| marks.get(*id)) != Some(*metadata))
            .partition(|(id, _)| names.as_ref().and_then(|names| names.next(id)).is_some_and(|(_, same)| same));
        let mut taken = BTreeSet::new();
        for (id, metadata) in same.into_iter().chain(others) {
            let picture = known.get(id.as_str());
            let decorative = metadata.decorative == Some(true);
            match kept(id, metadata).filter(|id| !taken.contains(id)).zip(next) {
                Some((id, new)) if picture.is_some_and(|[_, base64]| reworded(new, &id, base64)) => {}
                Some((now, _)) => { taken.insert(now.clone()); own.accessibility.insert(now, metadata.clone()); }
                None if picture.is_some_and(|[words, base64]| own_words(words, &said(base64))) || metadata.title.is_some() || metadata.description.is_some() => { undescribed.insert(id); }
                None => if marked_by_hand(id, decorative) { lost.push(format!("the mark of {id} as {} decoration {place}{}", if decorative { "a" } else { "no" }, card(id))); }
            }
        }
        let given = |id: &str| review.accessibility.get(id).and_then(|metadata| metadata.description.as_deref().or(metadata.title.as_deref())).or_else(|| known.get(id).map(|[words, _]| *words));
        lost.extend(undescribed.into_iter().map(|id| format!("the description of {id} {place}{}", known_by("", given(id)))));
        // A mark of the report that somebody has taken away stays away.
        let removed = |id: &str| !review.accessibility.contains_key(id) && element_list(&slide.elements).iter().any(|element| element.bounds().0 == id);
        for (id, _) in own_marks.into_iter().flatten().filter(|(id, metadata)| !metadata.generated && removed(id)) {
            match kept(id, &Default::default()).filter(|now| !taken.contains(now)).zip(next) {
                Some((now, new)) => if known.get(id.as_str()).is_none_or(|[_, base64]| !reworded(new, &now, base64)) { own.accessibility.remove(&now); }
                None => lost.push(format!("the mark of {id} as no decoration {place}{}", card(id))),
            }
        }
        if !review.reading_order.is_empty() {
            match &names { Some(names) => order = names.order(&review.reading_order), None => lost.push(format!("the reading order {place}")) }
        }
        let Some(new) = next else { continue; };
        let slide = &mut compiled.deck.slides[new];
        for (id, words) in descriptions { describe(&mut slide.elements, &id, &words); }
        // The elements stand in the order in which they are read.
        if !order.is_empty() { slide.elements.sort_by_key(|element| order.iter().position(|id| id == element.bounds().0)); }
        own.reading_order = order;
        slide.review = Some(own).filter(|review| *review != SlideReview::default());
    }
    if !moved.is_empty() {
        let message = format!("comments went along to slides that have another title now: {}; see whether they are still about them", moved.join(", "));
        compiled.issues.push(Issue { severity: "info".into(), code: "SLIDE_REVIEW_MOVED".into(), message });
    }
    if gone.is_empty() && lost.is_empty() { return; }
    let more = if lost.len() > 3 { format!(" and {} more", lost.len() - 3) } else { String::new() };
    // Nobody can bring back a comment without knowing which slide it was on, so all of these are named.
    let named = gone.into_iter().chain(lost.into_iter().take(3)).collect::<Vec<_>>().join(", ");
    compiled.issues.push(Issue { severity: "warning".into(), code: "SLIDE_REVIEW_REMOVED".into(), message: format!("the changed report has no place any more for what was set on the slides as they were before: {named}{more}; set again what is still needed") });
}
