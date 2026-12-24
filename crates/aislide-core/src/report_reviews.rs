//! What people have set on the slides of a report beside the elements, when these slides are made anew: comments, descriptions, the headers of a table and
//! the reading order. All of it goes to where the changed report has what it is about, and the caller is told what has no such place any more.
use crate::{model::{element_list, Deck, Element, Issue, Slide}, parts::state::{declared_headers, PartInstance}, report::{CompiledReport, Section}, report_pictures::stated, report_sources::{in_common, paired, said}, review::SlideReview};
use std::{cmp::Reverse, collections::{BTreeMap, BTreeSet}, mem::discriminant};

/// How much a text tells about a slide: a name or a sentence tells more than "Q1" or a number.
fn weight(text: &str) -> usize { text.chars().take(40).count() }

/// What a slide is known by: its title, and all that its section says beside it.
struct Known<'a> { section: &'a Section, title: &'a str, words: Vec<String> }

impl<'a> Known<'a> {
    fn of(section: &'a Section) -> Self { Self { section, title: section.title.trim(), words: said(section) } }

    fn weight(&self) -> usize { weight(self.title) + self.words.iter().map(|word| weight(word)).sum::<usize>() }

    fn titled(&self, other: &Known<'_>) -> bool { !self.title.is_empty() && self.title == other.title }

    fn says(&self, other: &Known<'_>) -> bool { !self.words.is_empty() && self.words == other.words }

    /// Whether it shows more than sentences.
    fn shows(&self) -> bool {
        let Section { metrics, rows, chart, part, graph, image, .. } = self.section;
        !metrics.is_empty() || !rows.is_empty() || chart.is_some() || part.is_some() || graph.is_some() || image.is_some()
    }
}

/// Which slide each old one is now. A title that only one slide had and only one has tells it wherever it stands, and so does all that a slide says beside its
/// title. Else it is one with its title or with half of what either of them says, or one of the same layout at its place among as many slides, unless it would
/// have gone past one that is known for sure: then it is another slide. A new subject has no comments.
fn slides(old: &[Section], new: &[Section]) -> Vec<Option<usize>> {
    let [was, now] = [old, new].map(|sections| sections.iter().map(Known::of).collect::<Vec<_>>());
    let once = |same: &dyn Fn(&Known<'_>) -> bool| [&was, &now].iter().all(|slides| slides.iter().filter(|slide| same(slide)).count() == 1);
    let (mut pairs, mut sure) = (Vec::new(), BTreeSet::new());
    for (left, one) in was.iter().enumerate() {
        let alone = [once(&|slide| one.titled(slide)), once(&|slide| one.says(slide))];
        for (right, other) in now.iter().enumerate() {
            let same = [one.titled(other), one.says(other)];
            let known = (0..2).any(|index| alone[index] && same[index]);
            let common = in_common(&one.words, &other.words).into_iter().map(weight).sum::<usize>() + if same[0] { weight(one.title) } else { 0 };
            let half = common > 0 && 2 * common >= one.weight().max(other.weight());
            let in_place = was.len() == now.len() && left == right && one.section.layout == other.section.layout && (common > 0 || !one.shows() && !other.shows());
            let rank = if same == [true; 2] { 0 } else if known { 1 } else if same[0] || half { 2 } else if in_place { 3 } else { continue };
            if known { sure.insert((left, right)); }
            pairs.push(((rank, Reverse(common)), left, right));
        }
    }
    let mut found = paired(was.len(), pairs);
    let fixed: Vec<(usize, usize)> = found.iter().enumerate().filter_map(|(left, right)| right.map(|right| (left, right))).filter(|pair| sure.contains(pair)).collect();
    for (left, slot) in found.iter_mut().enumerate() {
        if slot.is_some_and(|right| !sure.contains(&(left, right)) && fixed.iter().any(|(before, after)| (*before < left) != (*after < right))) { *slot = None; }
    }
    found
}

/// Whether two elements have the same content, in whatever look.
fn says_the_same(left: &Element, right: &Element) -> bool {
    let speaks = |element: &&Element| match element {
        Element::Text { text, .. } | Element::Shape { text, .. } => !text.trim().is_empty(),
        Element::Table { .. } | Element::Chart { .. } | Element::Picture { .. } => true,
        _ => false,
    };
    let [left, right] = [left, right].map(|element| element_list(std::slice::from_ref(element)).into_iter().filter(speaks).collect::<Vec<_>>());
    left.len() == right.len() && left.into_iter().zip(right).all(|pair| match pair {
        (Element::Text { text, .. } | Element::Shape { text, .. }, Element::Text { text: other, .. } | Element::Shape { text: other, .. }) => text == other,
        (Element::Table { rows, .. }, Element::Table { rows: others, .. }) => rows == others,
        (Element::Chart { kind, categories, series, .. }, Element::Chart { kind: other, categories: names, series: others, .. }) => {
            kind == other && categories == names && series.len() == others.len() && series.iter().zip(others).all(|(series, other)| series.name == other.name && series.values == other.values)
        }
        (Element::Picture { base64, .. }, Element::Picture { base64: other, .. }) => base64 == other,
        _ => false,
    })
}

/// The ID that an element of the slide `old` has on the slide `new`: a design puts the number of the slide into it.
fn renumbered(id: &str, old: usize, new: usize) -> String {
    id.strip_prefix(&format!("s{}-", old + 1)).map_or_else(|| id.to_owned(), |rest| format!("s{}-{rest}", new + 1))
}

/// The element of a new slide that an old one is now. A setting that is about its content (`same`) needs one with the same content. A chart, a table or a
/// picture has another ID in another design, and is known where the slide has only one that it can be.
fn counterpart(id: &str, (old, before): (usize, &Slide), (new, after): (usize, &Slide), same: bool) -> Option<String> {
    let element = element_list(&before.elements).into_iter().find(|element| element.bounds().0 == id)?;
    let own = renumbered(id, old, new);
    let alike: Vec<&Element> = element_list(&after.elements).into_iter().filter(|other| discriminant(*other) == discriminant(element) && (!same || says_the_same(element, other))).collect();
    let only = match alike[..] { [other] if matches!(other, Element::Table { .. } | Element::Chart { .. } | Element::Picture { .. }) => Some(other), _ => None };
    alike.iter().copied().find(|other| other.bounds().0 == own).or(only).map(|other| other.bounds().0.to_owned())
}

/// The pictures of a slide by their ID, each with its description and its bytes. A description stands in the element itself, and not among the settings.
fn pictures(slide: &Slide) -> BTreeMap<&str, [&str; 2]> {
    element_list(&slide.elements).into_iter().filter_map(|element| match element { Element::Picture { id, alt, base64, .. } => Some((id.as_str(), [alt.as_str(), base64.as_str()])), _ => None }).collect()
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

/// Takes over what people have set on the slides of `deck`, which were made from the sections `before` and have the managed parts `parts`: it goes to the slides
/// that were made from `report`, and a warning says what has no place there any more.
pub(crate) fn carry(deck: &Deck, parts: &[PartInstance], before: &[Section], report: &[Section], compiled: &mut CompiledReport) {
    let quiet = |slide: &Slide| slide.review.is_none() && pictures(slide).is_empty();
    if deck.slides.iter().all(quiet) { return; }
    let (slides, nothing) = (slides(before, report), SlideReview::default());
    let mut lost = Vec::new();
    for (old, slide) in deck.slides.iter().enumerate().filter(|(_, slide)| !quiet(slide)) {
        let review = slide.review.as_ref().unwrap_or(&nothing);
        let next = slides.get(old).copied().flatten().filter(|new| *new < compiled.deck.slides.len());
        let now = |id: &str, same: bool| next.and_then(|new| counterpart(id, (old, slide), (new, &compiled.deck.slides[new]), same));
        let mut own = next.and_then(|new| compiled.deck.slides[new].review.clone()).unwrap_or_default();
        let place = format!("on slide {}", old + 1);
        let (mut descriptions, mut order, mut undescribed) = (Vec::new(), Vec::new(), BTreeSet::new());
        let known = pictures(slide);
        let said = |base64: &str| before.get(old).map(|section| stated(section, base64)).unwrap_or_default();
        // What the report says about a picture by now is a later word than what was set on the slide, unless it said that before.
        let reworded = |new: usize, id: &str, base64: &str| {
            let (was, given) = (said(base64), pictures(&compiled.deck.slides[new]).get(id).map(|[given, _]| *given).unwrap_or_default());
            was != stated(&report[new], base64) && was.iter().all(|(alt, _)| alt != given)
        };
        let own_words = |words: &str, said: &BTreeSet<(String, bool)>| !words.trim().is_empty() && said.iter().all(|(alt, _)| alt.trim() != words.trim());
        for (id, [words, base64]) in &known {
            match now(id, true).zip(next) {
                Some((id, new)) => {
                    let has = pictures(&compiled.deck.slides[new]).get(id.as_str()).is_some_and(|[given, _]| given == words);
                    if !has && !reworded(new, &id, base64) { descriptions.push((id, (*words).to_owned())); }
                }
                // A picture that is not from the report was put on the slide by hand, and goes with the other edits.
                None => { let said = said(base64); if !said.is_empty() && own_words(words, &said) { undescribed.insert(*id); } }
            }
        }
        if next.is_some() {
            own.comments.clone_from(&review.comments);
            own.modern_threads.clone_from(&review.modern_threads);
        } else {
            let count = review.comments.len() + review.modern_threads.as_ref().map_or(0, Vec::len);
            if count > 0 { lost.push(format!("{count} comment{} {place}", if count == 1 { "" } else { "s" })); }
        }
        // What the core has written itself it writes again.
        let declared = |id: &str| parts.iter().filter(|part| part.slide_id == slide.id).find(|part| {
            slide.elements.iter().find(|element| element.bounds().0 == part.element_id).is_some_and(|part| element_list(std::slice::from_ref(part)).iter().any(|element| element.bounds().0 == id))
        }).and_then(|part| declared_headers(&part.spec));
        for (id, headers) in review.table_headers.iter().filter(|(id, headers)| declared(id) != Some(**headers)) {
            match now(id, false) { Some(id) => { own.table_headers.insert(id, *headers); } None => lost.push(format!("the headers of the table {id} {place}")) }
        }
        for (id, metadata) in review.accessibility.iter().filter(|(_, metadata)| !metadata.generated) {
            let picture = known.get(id.as_str());
            match now(id, true).zip(next) {
                Some((id, new)) if picture.is_some_and(|[_, base64]| reworded(new, &id, base64)) => {}
                Some((id, _)) => { own.accessibility.insert(id, metadata.clone()); }
                None if picture.is_some_and(|[words, base64]| own_words(words, &said(base64))) || metadata.title.is_some() || metadata.description.is_some() => { undescribed.insert(id); }
                // A picture that the report describes had its mark from somebody. Any other mark of a picture is written again with it.
                None if metadata.decorative == Some(true) && picture.is_none_or(|[_, base64]| { let said = said(base64); !said.is_empty() && said.iter().all(|(alt, decorative)| !decorative && !alt.trim().is_empty()) }) => {
                    lost.push(format!("the mark of {id} as a decoration {place}"));
                }
                None => {}
            }
        }
        lost.extend(undescribed.into_iter().map(|id| format!("the description of {id} {place}")));
        if !review.reading_order.is_empty() {
            let known = next.map(|new| review.reading_order.iter().map(|id| renumbered(id, old, new)).collect::<Vec<_>>());
            let top = next.map(|new| compiled.deck.slides[new].elements.iter().map(|element| element.bounds().0).collect::<BTreeSet<_>>());
            match known.zip(top).filter(|(known, top)| known.len() == top.len() && known.iter().map(String::as_str).collect::<BTreeSet<_>>() == *top) {
                Some((known, _)) => order = known,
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
    if lost.is_empty() { return; }
    let more = if lost.len() > 3 { format!(" and {} more", lost.len() - 3) } else { String::new() };
    lost.truncate(3);
    compiled.issues.push(Issue { severity: "warning".into(), code: "SLIDE_REVIEW_REMOVED".into(), message: format!("the changed report has no place any more for what was set on the slides as they were before: {}{more}; set again what is still needed", lost.join(", ")) });
}
