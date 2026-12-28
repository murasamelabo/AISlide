//! Which slides a changed report makes anew, and what the presentation is then. A section says the same if this program draws the same from the report as it was and as it is now: its slide
//! stays as somebody has left it, with everything that the file has of it. What the slide itself shows decides nothing, so neither another version of AISlide nor an edit by hand
//! makes a slide anew. What stays of such an edit on a slide that is made anew is the matter of `report_merge`.
use crate::{
    document::Document,
    fields::has_fields,
    model::{element_list, Deck, Element, Issue, Slide},
    parts::state::PartInstance,
    report::{designed, designed_name, is_fixed, Arrangement, CompiledReport, ReportInput},
    report_merge::Merged,
    report_names::words,
    report_reviews::{drawn, entitled, made, shown, slide_of, start},
    report_sources::without_files,
    sources::SourceDocument,
    Result,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, mem::discriminant};

/// The slide of a section as the document has it. A list of them is in the order of the sections before the change.
pub(crate) struct Former<'a> {
    pub(crate) slide: &'a Slide,
    /// Where the slide stands in the document.
    pub(crate) at: usize,
    /// The section of the changed report with the same ID, by its place there.
    pub(crate) next: Option<usize>,
    /// The section says the same, so the slide is not made anew.
    pub(crate) stays: bool,
    /// The slide keeps the notes that it has: the report says the same there, or its section is unchanged and somebody has written others.
    pub(crate) noted: bool,
}

/// What became of the slides, by their IDs: those that stayed, those that were made anew, those of new sections, those that are gone with theirs, and those that somebody has added.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SlideChanges { pub kept: Vec<String>, pub remade: Vec<String>, pub added: Vec<String>, pub removed: Vec<String>, pub own: Vec<String> }

/// Something that somebody has changed on a slide that is made anew: what the changed report has replaced, or what stays there although the report says something else. `what` is `text` or `content`
/// (a table, a chart, a picture or a diagram) for something of the report that says something else, `added` for something that is not of the report, `removed` for something of the report that was
/// taken off the slide, and is there again if it is replaced, `look` for another place, size or color or for a diagram that says the same, and `notes`. `was` is how the words by hand begin, or what
/// it was.
#[derive(Clone, Debug, Serialize)]
pub struct Edit {
    pub slide_id: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub element_id: Option<String>,
    pub what: &'static str,
    pub was: String,
}

/// How many edits an answer lists. The issue counts all of them.
pub(crate) const MOST: usize = 50;

/// Sets the number that a slide shows: as a field, and in the text that the fixed layouts have for it.
fn number(slide: &mut Slide, number: usize) {
    crate::fields::number_slide(&mut slide.elements, number);
    if let Some(page) = page(slide) { count(page, number); }
}

/// The number in the fixed layouts, which is an ordinary text. Somebody may have written something else there.
fn page(slide: &mut Slide) -> Option<&mut Element> {
    let counted = |text: &str| (2..=3).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit());
    slide.elements.iter_mut().find(|element| matches!(element, Element::Text { id, text, .. } if id == "page" && counted(text.trim())))
}

fn count(page: &mut Element, number: usize) {
    let Element::Text { text, format, .. } = page else { return; };
    *text = format!("{number:02}");
    // A text of a file has its look in its first run.
    format.paragraphs.truncate(1);
    for paragraph in &mut format.paragraphs {
        paragraph.runs.truncate(1);
        for run in &mut paragraph.runs { run.text.clone_from(text); }
    }
}

/// A slide without what depends on its place, and without its notes, which are a matter of their own.
pub(crate) fn placeless(slide: &Slide) -> Slide {
    let mut slide = Slide { notes: String::new(), notes_paragraphs: Vec::new(), ..slide.clone() };
    number(&mut slide, 0);
    slide
}

/// What a section makes of its slide: the elements and the definitions of the parts.
fn drawing(compiled: &CompiledReport, id: &str) -> Option<Value> {
    let parts: Vec<_> = compiled.parts.iter().filter(|part| part.slide_id == id).map(|part| (&part.element_id, &part.spec)).collect();
    slide_of(Some(compiled), id).map(|slide| json!([placeless(slide), parts]))
}

fn said(text: &str) -> String { text.split_whitespace().collect() }

pub(crate) fn has_design(document: &Document, preset: Option<&str>) -> bool {
    preset.is_none_or(|preset| document.deck.design.as_ref().is_some_and(|design| crate::design_presets::is_of(design, preset)))
}

/// The slides of the report `before`, which `was` has as this program makes them, and what becomes of them with the report `after`, from which it has made `compiled`. Both reports name their
/// pictures, and `whole` is the second one with the pictures themselves. In the design of another `preset` all slides are made anew.
pub(crate) fn former<'a>(document: &'a Document, [before, after]: [&ReportInput; 2], whole: &ReportInput, was: Option<&CompiledReport>, compiled: &CompiledReport, preset: Option<&str>) -> Result<Vec<Former<'a>>> {
    let was_drawn = was.filter(|_| has_design(document, preset));
    // The arrangement of the changed report says nothing about its sections, so both reports are compared in one. One text without room in the changed layouts of the design gives all slides the
    // plain arrangement. A slide at the fixed places is compared there, though a deck that has got a design, or a section that needs one, has the slides that are made anew in that by now.
    let cramped = was_drawn.is_some_and(|was| was.cramped != compiled.cramped);
    let arrangement = if cramped { Arrangement::Plain } else { Arrangement::Designed };
    let plain = if cramped { made(document, arrangement) } else { None };
    let again = was_drawn.filter(|was| cramped || !was.deck.slides.iter().chain(&compiled.deck.slides).all(designed)).and_then(|_| drawn(document, whole, arrangement));
    let pair = plain.as_ref().or(was_drawn).map(|was| (was, again.as_ref().unwrap_or(compiled)));
    before.sections.iter().map(|section| -> Result<Former<'a>> {
        let at = document.deck.slides.iter().position(|slide| slide.id == section.id).ok_or_else(|| crate::Error::Invalid(format!("the section {} has no slide", section.id)))?;
        let (slide, next) = (&document.deck.slides[at], after.sections.iter().position(|other| other.id == section.id));
        let stays = next.is_some() && pair.is_some_and(|(was, now)| { let was = drawing(was, &section.id); was.is_some() && was == drawing(now, &section.id) });
        let noted = match next.zip(slide_of(was, &section.id)) {
            Some((next, was)) if was.notes.trim() == compiled.deck.slides[next].notes.trim() => true,
            Some((next, was)) => {
                let plain = |notes: &str| said(&without_files(notes, &document.sources));
                serde_json::to_value(section)? == serde_json::to_value(&after.sections[next])? && plain(&slide.notes) != plain(&was.notes)
            }
            None => false,
        };
        Ok(Former { slide, at, next, stays, noted })
    }).collect()
}

/// Gives the notes that a slide keeps to the one that is made anew in its place, without the lines about the files: these come again with the links. Says where somebody has written others
/// than the report has, for they name its former source.
pub(crate) fn keep_notes(document: &Document, before: &ReportInput, former: &[Former<'_>], made: Option<&CompiledReport>, compiled: &mut CompiledReport) {
    let mut others = Vec::new();
    for (section, former) in before.sections.iter().zip(former).filter(|(_, former)| former.noted) {
        let Some(next) = former.next else { continue; };
        let slide = &mut compiled.deck.slides[next];
        if slide_of(made, &section.id).is_some_and(|was| was.notes.trim() != slide.notes.trim()) { others.push(entitled(former.at, &section.title, others.len())); }
        if !former.stays { slide.notes = without_files(&former.slide.notes, &document.sources); }
    }
    if others.is_empty() { return; }
    let message = format!("the notes of these slides were changed by hand and stay, so they still name the former source of the report: {}", others.join(", "));
    compiled.issues.push(Issue { severity: "info".into(), code: "SLIDE_NOTES_KEPT".into(), message });
}

pub(crate) fn find<'a>(list: &[&'a Element], id: &str) -> Option<&'a Element> { list.iter().copied().find(|element| element.bounds().0 == id) }

/// Whether an element says something that nothing else can say for it.
pub(crate) fn speaks(element: &Element) -> bool { matches!(element, Element::Picture { .. }) || !words(element).is_empty() }

pub(crate) fn same(left: &Element, right: &Element) -> bool {
    match (left, right) {
        (Element::Picture { base64, .. }, Element::Picture { base64: other, .. }) => base64 == other || crate::media::redrawn(base64, other),
        _ => words(left) == words(right),
    }
}

/// Whether one of these elements says what this one does. For a text that is each of its lines or all of them together, wherever they stand, also in other lines, but never as a part of
/// one: 1280 does not say 128.
pub(crate) fn says(elements: &[&Element], element: &Element) -> bool {
    let lines = |element: &Element| match element {
        Element::Text { text, .. } | Element::Shape { text, .. } => Some(text.lines().map(said).filter(|line| !line.is_empty()).collect::<Vec<_>>()),
        _ => None,
    };
    let Some(own) = lines(element) else { return elements.iter().any(|other| discriminant(*other) == discriminant(element) && same(other, element)); };
    let others: Vec<Vec<String>> = elements.iter().filter_map(|other| lines(other)).collect();
    // Whether the first of these lines, as many as it takes, are these words.
    let begin = |lines: &[String], words: &str| {
        let mut rest = words;
        for line in lines {
            match rest.strip_prefix(line.as_str()) { Some("") => return true, Some(more) => rest = more, None => return false }
        }
        false
    };
    let stands = |words: &str| others.iter().any(|lines| (0..lines.len()).any(|from| begin(&lines[from..], words)));
    own.iter().all(|line| stands(line)) || stands(&own.concat())
}

/// How something begins that is replaced by `other`, or what it is where it has no words. Of a table it is the first cell that the other one does not have.
pub(crate) fn begins(element: &Element, other: Option<&Element>) -> String {
    let cell = match (element, other) {
        (Element::Table { rows, .. }, Some(Element::Table { rows: others, .. })) => rows.iter().flatten().find(|cell| !cell.trim().is_empty() && !others.iter().flatten().any(|other| other == *cell)).map(String::as_str),
        _ => None,
    };
    cell.or_else(|| shown(element)).map_or_else(|| match element {
        Element::Picture { .. } => "picture", Element::Table { .. } => "table", Element::Chart { .. } => "chart", Element::Connector { .. } => "line", Element::Group { .. } => "group", _ => "shape",
    }.to_owned(), start)
}

/// Whether an element only counts the slides, the chapters or the steps. That is no edit, whatever it says.
pub(crate) fn counts(slide: &str, element: &Element) -> bool {
    let own = designed_name(slide, element.bounds().0).unwrap_or(element.bounds().0);
    has_fields(element) || ["page", "number"].contains(&own) || own.ends_with(".number")
}

/// What somebody had changed on the slide `own`, which its section had made as `was`, and what is not on the slide `now` that takes its place. Only what something says counts: a file has
/// other places and looks than the report gives.
fn replaced(own: &Slide, was: &Slide, now: &Slide) -> Vec<(String, &'static str, String)> {
    let [listed, was, now] = [own, was, now].map(|slide| element_list(&slide.elements));
    let counts = |element: &Element| counts(&own.id, element);
    let (mut found, mut below) = (Vec::new(), 0_usize);
    for &element in &listed {
        if below > 0 { below -= 1; continue; }
        if counts(element) { continue; }
        let id = element.bounds().0;
        // What has its name there decides, whatever another one says.
        let there = || find(&now, id).map_or_else(|| says(&now, element), |now| same(element, now));
        let what = match find(&was, id) {
            Some(was) if same(element, was) => None,
            // Without its words it is as good as taken away.
            Some(was) if !speaks(element) => { if find(&now, id).map_or_else(|| says(&now, was), |now| same(now, was)) { found.push((id.to_owned(), "removed", begins(was, None))); } None }
            Some(was) => (!there()).then(|| (if matches!(element, Element::Text { .. } | Element::Shape { .. }) { "text" } else { "content" }, begins(element, Some(was)))),
            None if speaks(element) => (!says(&was, element) && !there()).then(|| ("added", begins(element, None))),
            None => {
                let inside = match element { Element::Group { children, .. } => element_list(children), _ => Vec::new() };
                let own = designed_name(&own.id, id).is_none() && !is_fixed(id) && find(&now, id).is_none() && inside.iter().all(|child| find(&was, child.bounds().0).is_none());
                if own { below = inside.len(); }
                own.then(|| ("added", begins(element, None)))
            }
        };
        found.extend(what.map(|(what, was)| (id.to_owned(), what, was)));
    }
    let gone = |element: &Element| find(&listed, element.bounds().0).is_none() && !counts(element) && speaks(element) && !says(&listed, element) && says(&now, element);
    found.extend(was.iter().copied().filter(|element| gone(element)).map(|element| (element.bounds().0.to_owned(), "removed", begins(element, None))));
    found
}

/// The edits by hand that the changed report replaces, slide by slide. What the slide says as well that takes the place of the former one is none of them. The slides in `compiled` have by now what
/// is `merged` into them.
pub(crate) fn overwritten(former: &[Former<'_>], made: Option<&CompiledReport>, compiled: &CompiledReport, merged: &Merged, sources: &[SourceDocument]) -> Vec<Edit> {
    let mut found: Vec<Edit> = Vec::new();
    for former in former {
        let (own, Some((was, now))) = (former.slide, slide_of(made, &former.slide.id).zip(former.next.map(|next| &compiled.deck.slides[next]))) else { continue; };
        if !former.stays { found.extend(merged.lost.iter().filter(|edit| edit.slide_id == own.id).cloned()); }
        let mut add = |element_id: Option<String>, what: &'static str, was: String| found.push(Edit { slide_id: own.id.clone(), element_id, what, was });
        if !former.stays { for (id, what, was) in replaced(own, was, now) { if !merged.told.contains(&(own.id.clone(), id.clone())) { add(Some(id), what, was); } } }
        let [notes, was, now] = [own, was, now].map(|slide| without_files(&slide.notes, sources));
        if !former.noted && !notes.trim().is_empty() && said(&notes) != said(&was) && said(&notes) != said(&now) { add(None, "notes", start(&notes)); }
    }
    found
}

/// Says which edits are gone, which stay although the report says something else, what lies over something new by now, and on which slides nobody can tell because the report does not say any more
/// what they had.
pub(crate) fn warn(before: &ReportInput, former: &[Former<'_>], made: Option<&CompiledReport>, overwritten: &[Edit], merged: &Merged, issues: &mut Vec<Issue>) {
    let mut say = |severity: &str, code: &str, message: String| issues.push(Issue { severity: severity.into(), code: code.into(), message });
    let slides = || before.sections.iter().zip(former).filter(|(_, former)| former.next.is_some());
    // The slides with the first ones of what is said about each.
    let listed = |entries: &dyn Fn(&str) -> Vec<String>| -> Option<String> {
        let told: Vec<String> = slides().filter_map(|(section, former)| {
            let own = entries(&section.id);
            let more = if own.len() > 3 { format!(" and {} more", own.len() - 3) } else { String::new() };
            (!own.is_empty()).then(|| format!("{} ({}{more})", entitled(former.at, &section.title, 0), own[..own.len().min(3)].join(", ")))
        }).collect();
        let more = if told.len() > 5 { format!(" and {} more slides", told.len() - 5) } else { String::new() };
        (!told.is_empty()).then(|| format!("{}{more}", told[..told.len().min(5)].join(", ")))
    };
    let of = |edits: &[Edit]| listed(&|slide| edits.iter().filter(|edit| edit.slide_id == slide).map(|edit| format!("{} \"{}\"", edit.what, edit.was)).collect());
    if let Some(told) = of(overwritten) { say("warning", "SLIDE_EDITS_REPLACED", format!("what somebody had changed on these slides is replaced by the changed report: {told}. Undo brings it back")); }
    if let Some(told) = of(&merged.kept) {
        say("info", "SLIDE_EDITS_KEPT", format!("what somebody has changed on these slides stays, for the report says the same there as before, so these slides differ from the report: {told}. Put it into the report as well, or take it back on the slide"));
    }
    if let Some(told) = listed(&|slide| merged.over.iter().filter(|(own, _)| own == slide).map(|(_, element)| element.clone()).collect()) {
        say("warning", "SLIDE_EDITS_OVERLAP", format!("something that somebody has drawn or changed lies over what the changed report has there: {told}. Look at a preview of the slide and move it"));
    }
    let unknown: Vec<(usize, &str)> = slides().filter(|(section, _)| slide_of(made, &section.id).is_none()).map(|(section, former)| (former.at, section.title.as_str())).collect();
    if !unknown.is_empty() {
        let named = unknown.iter().enumerate().map(|(count, (at, title))| entitled(*at, title, count)).collect::<Vec<_>>().join(", ");
        say("warning", "SLIDE_EDITS_UNKNOWN", format!("the report as it was cannot be drawn any more for these slides, so they were made anew, and nobody can tell what somebody had changed on them: {named}. Undo brings them back"));
    }
}

/// A slide of the changed presentation: that of a section, by its place in the report, or one that somebody has added, by its place in the document.
#[derive(Clone, Copy)]
pub(crate) enum Stand { Section(usize), Own(usize) }

/// The slides in the order of the changed report, which has so many sections. A slide that somebody has added stays behind the slide that it stands behind. If that one goes, it comes behind the
/// nearest one before it that is still there, or to the front.
pub(crate) fn order(document: &Document, former: &[Former<'_>], sections: usize) -> Vec<Stand> {
    let of_report: BTreeMap<usize, Option<usize>> = former.iter().map(|former| (former.at, former.next)).collect();
    let (mut behind, mut last): (BTreeMap<Option<usize>, Vec<Stand>>, _) = (BTreeMap::new(), None);
    for at in 0..document.deck.slides.len() {
        match of_report.get(&at) { Some(next) => last = next.or(last), None => behind.entry(last).or_default().push(Stand::Own(at)) }
    }
    let mut order = behind.remove(&None).unwrap_or_default();
    for section in 0..sections {
        order.push(Stand::Section(section));
        order.extend(behind.remove(&Some(section)).into_iter().flatten());
    }
    order
}

pub(crate) fn changes(document: &Document, after: &ReportInput, former: &[Former<'_>], order: &[Stand]) -> SlideChanges {
    let mut changes = SlideChanges { removed: former.iter().filter(|former| former.next.is_none()).map(|former| former.slide.id.clone()).collect(), ..Default::default() };
    for stand in order {
        match *stand {
            Stand::Own(at) => changes.own.push(document.deck.slides[at].id.clone()),
            Stand::Section(section) => {
                let list = match former.iter().find(|former| former.next == Some(section)) { Some(former) if former.stays => &mut changes.kept, Some(_) => &mut changes.remade, None => &mut changes.added };
                list.push(after.sections[section].id.clone());
            }
        }
    }
    changes
}

/// The presentation with the slides of `compiled` where a section has changed, and with its own ones everywhere else. `renamed`: the report has another title. In the design of another `preset`
/// the slides that somebody has added get that one too.
pub(crate) fn assemble(document: &Document, compiled: &mut CompiledReport, former: &[Former<'_>], order: &[Stand], renamed: bool, preset: Option<&str>) -> Result<(Deck, Vec<PartInstance>)> {
    let own = &document.deck;
    let another = preset.filter(|_| !has_design(document, preset));
    let mut added: BTreeMap<usize, Slide> = order.iter().filter_map(|stand| match *stand { Stand::Own(at) => Some((at, own.slides[at].clone())), Stand::Section(_) => None }).collect();
    if let Some(preset) = another.filter(|_| !added.is_empty()) {
        let slides: Vec<Slide> = added.values().cloned().collect();
        let (dressed, warnings) = crate::design_presets::apply_with_warnings(Deck { slides, ..own.clone() }, preset)?;
        compiled.issues.extend(warnings.into_iter().map(|warning| {
            let slide = dressed.slides.get(warning.page_index).map_or("", |slide| slide.id.as_str());
            Issue { severity: "warning".into(), code: warning.code, message: format!("slide_id {slide}: {}", warning.message) }
        }));
        added = added.into_keys().zip(dressed.slides).collect();
    }
    let mut slides = Vec::with_capacity(order.len());
    let mut anew = BTreeSet::new();
    for (place, stand) in order.iter().enumerate() {
        let section = match *stand { Stand::Section(section) => section, Stand::Own(at) => { slides.extend(added.remove(&at)); continue; } };
        let made = &compiled.deck.slides[section];
        let former = former.iter().find(|former| former.next == Some(section));
        if let Some(former) = former.filter(|former| former.stays) {
            let mut slide = former.slide.clone();
            if !former.noted && slide.notes != made.notes { slide.notes.clone_from(&made.notes); slide.notes_paragraphs.clear(); }
            // The fields follow the place of their slide by themselves.
            if former.at != place { if let Some(page) = page(&mut slide) { count(page, place + 1); } }
            slides.push(slide);
            continue;
        }
        let mut slide = made.clone();
        number(&mut slide, place + 1);
        if let Some(former) = former.filter(|former| former.slide.notes == slide.notes) { slide.notes_paragraphs.clone_from(&former.slide.notes_paragraphs); }
        // In a file every slide has a layout, also one with fixed places.
        if document.origin.is_some() && slide.layout_id.is_none() {
            let open = || own.design.as_ref().and_then(|design| design.open_layout()).map(|layout| layout.id.clone());
            slide.layout_id = former.and_then(|former| former.slide.layout_id.clone()).or_else(open);
        }
        anew.insert(slide.id.clone());
        slides.push(slide);
    }
    let places: BTreeMap<&str, usize> = slides.iter().enumerate().map(|(place, slide)| (slide.id.as_str(), place)).collect();
    let mut parts: Vec<PartInstance> = document.parts.iter().filter(|part| places.contains_key(part.slide_id.as_str()) && !anew.contains(&part.slide_id)).cloned().collect();
    if !anew.is_empty() {
        parts.extend(compiled.parts.iter().filter(|part| anew.contains(&part.slide_id)).cloned());
        parts.sort_by_key(|part| places.get(part.slide_id.as_str()).copied());
    }
    let title = (if renamed { &compiled.deck.title } else { &own.title }).clone();
    let design = (if another.is_some() { &compiled.deck.design } else { &own.design }).clone();
    let deck = Deck { version: own.version, title, width: own.width, height: own.height, slides, design, embedded_fonts: own.embedded_fonts.clone(), auxiliary_design: own.auxiliary_design.clone() };
    Ok((deck, parts))
}
