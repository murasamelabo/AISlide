//! What people have set on the slides of a report beside the elements, when these slides are made anew: comments, descriptions, the headers of a table and
//! the reading order. All of it goes to where the changed report has what it is about, and the caller is told what has no such place any more.
use crate::{document::Document, model::{element_list, Element, Issue, Slide}, parts::state::declared_headers, report::{CompiledReport, Section}, report_pictures::stated, report_cards::{Matched, Side}, report_slides::{has_title, other_name, other_words}, review::SlideReview};
use std::{cell::OnceCell, collections::{BTreeMap, BTreeSet}, iter};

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

/// A slide and the elements that are on it by now, each by the ID that it had before.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Successor { pub slide_id: String, pub elements: BTreeMap<String, String> }

/// The same names the other way round: by the ID that a slide has now, the one that it had before. No two slides and no two elements become the same one.
pub(crate) fn backwards<'a>(names: impl IntoIterator<Item = (&'a String, &'a Successor)>) -> BTreeMap<String, Successor> {
    names.into_iter().map(|(id, now)| (now.slide_id.clone(), Successor { slide_id: id.clone(), elements: now.elements.iter().map(|(id, now)| (now.clone(), id.clone())).collect() })).collect()
}

/// Which slide each one of a document is by now, which was made from the sections `before` and looked like `made` then, and which element each of its elements
/// is. `slides` tells the first of the two, and a slide that is on none of the new ones has nothing.
pub(crate) fn successors(Document { deck, parts, .. }: &Document, made: Option<&CompiledReport>, before: &[Section], report: &[Section], compiled: &CompiledReport, slides: &[Option<usize>]) -> BTreeMap<String, Option<Successor>> {
    deck.slides.iter().enumerate().map(|(old, slide)| {
        let next = slides.get(old).copied().flatten().zip(before.get(old)).and_then(|(new, section)| Some((new, section, compiled.deck.slides.get(new)?)));
        let found = next.map(|(new, section, now)| Successor {
            slide_id: now.id.clone(), elements: Matched::of(Side::of(old, slide, section, parts, made), Side::of(new, now, &report[new], &compiled.parts, None)).successors(),
        });
        (slide.id.clone(), found)
    }).collect()
}

/// Takes over what people have set on the slides of a document, which were made from the sections `before` and looked like `made` then: it goes to the slides
/// that were made from `report`, and a warning says what has no place there any more. `slides` tells which one of them each slide is. Where a slide has another
/// title by now, somebody has to see whether its comments are still about it, so these are named as well.
pub(crate) fn carry(Document { deck, parts, .. }: &Document, made: Option<&CompiledReport>, before: &[Section], report: &[Section], compiled: &mut CompiledReport, slides: &[Option<usize>]) {
    let quiet = |slide: &Slide| slide.review.is_none() && pictures(slide).is_empty();
    let nothing = SlideReview::default();
    let (mut gone, mut moved, mut lost) = (Vec::new(), Vec::new(), Vec::new());
    for (old, slide) in deck.slides.iter().enumerate().filter(|(_, slide)| !quiet(slide)) {
        let review = slide.review.as_ref().unwrap_or(&nothing);
        let next = slides.get(old).copied().flatten();
        let matched = next.map(|new| Matched::of(Side::of(old, slide, &before[old], parts, made), Side::of(new, &compiled.deck.slides[new], &report[new], &compiled.parts, None)));
        let now = |id: &str, same: bool| matched.as_ref()?.counterpart(id, same).map(|element| element.bounds().0.to_owned());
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
            match now(id, true).zip(next) {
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
            // A title with the date of the next report is the same one. Where a slide with such a title stays, as that of one week among several, it is another one.
            let both = |now: &str| title.trim() != now.trim() && before.iter().any(|one| !other_words(&one.title, title) && report.iter().any(|other| other.title.trim() == one.title.trim()));
            match next.map(|new| (new, report[new].title.as_str())) {
                Some((new, now)) if (other_name(title, now) || both(now)) && !has_title(slide, old, now) => moved.push(format!("{comments} from {} to {}", entitled(old, title, moved.len()), entitled(new, now, moved.len()))),
                Some(_) => {}
                None => gone.push(format!("{comments} on {}", entitled(old, title, gone.len()))),
            }
        }
        // What the core has written itself it writes again.
        let declared = |id: &str| parts.iter().filter(|part| part.slide_id == slide.id).find(|part| {
            slide.elements.iter().find(|element| element.bounds().0 == part.element_id).is_some_and(|part| element_list(std::slice::from_ref(part)).iter().any(|element| element.bounds().0 == id))
        }).and_then(|part| declared_headers(&part.spec));
        for (id, headers) in review.table_headers.iter().filter(|(id, headers)| declared(id) != Some(**headers)) {
            // A slide may have another table that somebody has put there.
            match now(id, true).or_else(|| now(id, false)) { Some(id) => { own.table_headers.insert(id, *headers); } None => lost.push(format!("the headers of the table {id} {place}")) }
        }
        // Whether somebody has marked an element, or taken its mark away. The report has marked some of its pictures itself, and does so again.
        let as_made = made.and_then(|made| made.deck.slides.get(old));
        let own_marks = as_made.and_then(|slide| slide.review.as_ref()).map(|review| &review.accessibility);
        let marked_by_hand = |id: &str, decorative: bool| match as_made.filter(|slide| element_list(&slide.elements).iter().any(|element| element.bounds().0 == id)) {
            Some(slide) => decorative != slide.review.as_ref().and_then(|review| review.accessibility.get(id)).is_some_and(|given| given.decorative == Some(true)),
            None => decorative && known.get(id).is_none_or(|[_, base64]| { let said = said(base64); !said.is_empty() && said.iter().all(|(alt, decorative)| !decorative && !alt.trim().is_empty()) }),
        };
        // The words that somebody has given to an element come first, and then the marks of what is known by its card. Any other mark stays at its own place or, if
        // the mark of another card is there by now, comes to the one that this has left.
        let (described, marked): (Vec<_>, Vec<_>) = review.accessibility.iter().filter(|(id, metadata)| !metadata.generated && own_marks.and_then(|marks| marks.get(*id)) != Some(*metadata)).partition(|(_, metadata)| metadata.title.is_some() || metadata.description.is_some());
        let (mut taken, mut left) = (BTreeMap::new(), Vec::new());
        for (id, metadata) in described.into_iter().chain(marked) {
            let picture = known.get(id.as_str());
            match now(id, true).filter(|id| !taken.contains_key(id)).zip(next) {
                Some((id, new)) if picture.is_some_and(|[_, base64]| reworded(new, &id, base64)) => {}
                Some((now, _)) => { taken.insert(now.clone(), id); own.accessibility.insert(now, metadata.clone()); }
                None if picture.is_some_and(|[words, base64]| own_words(words, &said(base64))) || metadata.title.is_some() || metadata.description.is_some() => { undescribed.insert(id); }
                None => left.push((id, metadata)),
            }
        }
        let apart = OnceCell::new();
        let card = |id: &str| {
            let side = match &matched { Some(matched) => Some(&matched.was), None => apart.get_or_init(|| Some(Side::of(old, slide, before.get(old)?, parts, made))).as_ref() };
            match side.and_then(|side| side.beside(id)) {
                Some(words) => known_by("beside ", Some(words)),
                None => known_by("", element_list(&slide.elements).into_iter().find(|element| element.bounds().0 == id).and_then(shown)),
            }
        };
        for (id, metadata) in left {
            let beside = |id: &str| Some(matched.as_ref()?.decoration(id)?.bounds().0.to_owned());
            let last = iter::successors(beside(id), |place| beside(taken.get(place)?)).take(taken.len() + 1).last();
            let decorative = metadata.decorative == Some(true);
            if let Some(place) = last.filter(|place| !taken.contains_key(place)) { taken.insert(place.clone(), id); own.accessibility.insert(place, metadata.clone()); }
            else if marked_by_hand(id, decorative) { lost.push(format!("the mark of {id} as {} decoration {place}{}", if decorative { "a" } else { "no" }, card(id))); }
        }
        let given = |id: &str| review.accessibility.get(id).and_then(|metadata| metadata.description.as_deref().or(metadata.title.as_deref())).or_else(|| known.get(id).map(|[words, _]| *words));
        lost.extend(undescribed.into_iter().map(|id| format!("the description of {id} {place}{}", known_by("", given(id)))));
        // A mark of the report that somebody has taken away stays away.
        let removed = |id: &str| !review.accessibility.contains_key(id) && element_list(&slide.elements).iter().any(|element| element.bounds().0 == id);
        for (id, _) in own_marks.into_iter().flatten().filter(|(id, metadata)| !metadata.generated && removed(id)) {
            match now(id, true).filter(|now| !taken.contains_key(now)).zip(next) {
                Some((now, new)) => if known.get(id.as_str()).is_none_or(|[_, base64]| !reworded(new, &now, base64)) { own.accessibility.remove(&now); }
                None => lost.push(format!("the mark of {id} as no decoration {place}{}", card(id))),
            }
        }
        if !review.reading_order.is_empty() {
            match next.zip(matched.as_ref()).and_then(|(new, matched)| matched.order(&review.reading_order, &compiled.deck.slides[new].elements)) {
                Some(read) => order = read,
                None => lost.push(format!("the reading order {place}")),
            }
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
