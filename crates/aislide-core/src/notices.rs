//! What the answer of an edit says besides the document: warnings, review settings that were lost, and the findings about its diagrams.

use crate::{document::{Document, DroppedReview, TransactionResult}, export_static::RenderWarning, model::{element_list, Deck}, parts::PartData, rich_text::StyleInheritanceWarning, text_ops::StalePartNotice, Result};
use std::collections::BTreeSet;

/// What the steps of an edit said, and what its answer looks at in the document that it leaves. Slides and elements go by their IDs.
#[derive(Default)]
pub(crate) struct Said {
    pub notices: Vec<RenderWarning>,
    pub dropped_review: Vec<DroppedReview>,
    /// Texts with new words: the answer says which of them have too little room.
    pub texts: BTreeSet<(String, String)>,
    /// Diagrams that were drawn: the answer has the findings about them.
    pub diagrams: BTreeSet<(String, String)>,
    /// Slides whose effects the answer counts.
    pub effects: BTreeSet<String>,
}

/// The warnings that every answer works out from the document that the edit leaves.
const FOUND: [&str; 4] = ["MANAGED_PART_STALE", "TEXT_OVERFLOW", "EFFECT_APPROXIMATION", "EFFECT_ANALYSIS_UNAVAILABLE"];

impl Said {
    /// A part was drawn, which lost these review settings and gave these warnings.
    pub(crate) fn part(&mut self, slide_id: &str, id: &str, data: &PartData, (dropped, notices): (Vec<DroppedReview>, Vec<RenderWarning>)) {
        self.dropped_review.extend(dropped);
        self.notices.extend(notices);
        self.effects.insert(slide_id.into());
        if matches!(data, PartData::Diagram { .. }) { self.diagrams.insert((slide_id.into(), id.into())); }
    }

    /// A text got new words, and some of them had to take the look of others.
    pub(crate) fn words(&mut self, slide_id: &str, page_index: usize, id: &str, inherited: Vec<StyleInheritanceWarning>) {
        self.notices.extend(inherited.into_iter().map(|warning| RenderWarning::on_slide("RICH_TEXT_STYLE_INHERITED", page_index, id, warning.message)));
        self.texts.insert((slide_id.into(), id.into()));
    }

    /// Keeps what a step said that has an answer of its own, and gives its document. What the last answer works out itself is left out: a later step may
    /// have changed it.
    pub(crate) fn step(&mut self, result: TransactionResult) -> Document {
        self.notices.extend(result.render_warnings.into_iter().filter(|warning| !FOUND.contains(&warning.code.as_str())));
        self.dropped_review.extend(result.dropped_review);
        result.document
    }

    /// Elements were removed from a slide. A later step may give one of their IDs to a new element, and what was said about the old one is not about that.
    pub(crate) fn forget(&mut self, slide_id: &str, page_index: usize, removed: &BTreeSet<String>) {
        self.notices.retain(|warning| warning.page_index != page_index || warning.scope.as_deref() != Some("slide") || !removed.iter().any(|id| names(&warning.element_id, id)));
        self.dropped_review.retain(|entry| entry.slide_id != slide_id || !removed.contains(&entry.part_id));
        self.texts.retain(|(slide, id)| slide != slide_id || !removed.contains(id));
        self.diagrams.retain(|(slide, id)| slide != slide_id || !removed.contains(id));
    }
}

/// Whether a warning about `target` is about this element. A cell of a table goes by the ID of the table with [row,column] after it.
fn names(target: &str, id: &str) -> bool { target.strip_prefix(id).is_some_and(|rest| rest.is_empty() || rest.starts_with('[')) }

/// Completes the answer of an edit with what its steps said, judged by the document that it leaves: nothing about elements that are gone, nothing twice.
pub(crate) fn answer(mut result: TransactionResult, mut said: Said) -> Result<TransactionResult> {
    let deck = &result.document.deck;
    let page = |slide_id: &str| deck.slides.iter().position(|slide| slide.id == slide_id);
    let stands = |page: usize, id: &str| deck.slides.get(page).is_some_and(|slide| element_list(&slide.elements).into_iter().any(|element| names(id, element.bounds().0)));
    let effects: BTreeSet<usize> = said.effects.iter().filter_map(|slide_id| page(slide_id)).collect();
    let texts: Vec<(usize, String)> = said.texts.iter().filter_map(|(slide_id, id)| Some((page(slide_id)?, id.clone()))).collect();
    let mut warnings = crate::render::validated_authoring_effect_warnings(deck, &effects.into_iter().collect::<Vec<_>>())?;
    warnings.append(&mut result.render_warnings);
    said.notices.retain(|warning| warning.scope.as_deref() != Some("slide") || stands(warning.page_index, &warning.element_id));
    warnings.append(&mut said.notices);
    // The edit stands without fonts to measure its texts with, and then nothing is known about their room.
    warnings.extend(overflow(deck, &texts).unwrap_or_default());
    once(&mut warnings);
    said.dropped_review.retain(|entry| page(&entry.slide_id).is_some_and(|page| stands(page, &entry.part_id)));
    said.diagrams.retain(|(slide_id, id)| page(slide_id).is_some_and(|page| stands(page, id)));
    result.render_warnings = warnings;
    result.dropped_review = said.dropped_review;
    Ok(crate::graphs::annotate_transaction(result, &said.diagrams))
}

/// Leaves each warning once, where it comes first.
pub(crate) fn once(warnings: &mut Vec<RenderWarning>) {
    let mut keys = BTreeSet::new();
    warnings.retain(|warning| keys.insert((warning.page_index, warning.element_id.clone(), warning.element_ids.clone(), warning.scope.clone(), warning.code.clone(), warning.message.clone())));
}

/// The managed parts that an edit has made stale, other than by the size of their page. The copy of a part that was stale before is none of them.
pub(crate) fn stale_parts(before: &Document, after: &Document) -> Vec<StalePartNotice> {
    let managed: BTreeSet<(&str, &str)> = before.parts.iter().filter(|part| !part.edited()).map(|part| (part.slide_id.as_str(), part.element_id.as_str())).collect();
    after.parts.iter().filter(|part| part.edited() && managed.contains(&(part.slide_id.as_str(), part.element_id.as_str())))
        .map(|part| StalePartNotice { slide_id: part.slide_id.clone(), part_id: part.element_id.clone() }).collect()
}

/// A warning for each part that an edit of `before` has made stale, other than by the size of its page.
pub(crate) fn warn_of_stale_parts(before: &Document, result: &mut TransactionResult) {
    let deck = &result.document.deck;
    result.render_warnings.extend(stale_parts(before, &result.document).into_iter().map(|StalePartNotice { slide_id, part_id }| {
        let page_index = deck.slides.iter().position(|slide| slide.id == slide_id).unwrap_or(0);
        let message = format!("Managed part '{part_id}' on slide '{slide_id}' became stale after a direct edit; update_part refuses it until that edit is undone. To keep a part managed, change it with update_part instead");
        RenderWarning::on_slide("MANAGED_PART_STALE", page_index, part_id, message)
    }));
}

/// Which of these texts, by the page and the ID, have too little room for their words.
pub(crate) fn overflow(deck: &Deck, targets: &[(usize, String)]) -> Result<Vec<RenderWarning>> {
    let mut by_page: std::collections::BTreeMap<usize, BTreeSet<&str>> = std::collections::BTreeMap::new();
    for (page, id) in targets { by_page.entry(*page).or_default().insert(id.as_str()); }
    let mut warnings = Vec::new();
    for (page, ids) in by_page {
        let Some(slide) = deck.slides.get(page) else { continue; };
        let single = Deck { slides: vec![slide.clone()], ..deck.clone() };
        let report = crate::layout::measure_visible_layout(&single)?;
        for measurement in report.measurements {
            if !measurement.overflow { continue; }
            let matched = ids.iter().any(|id| measurement.element_id == *id || measurement.element_id.starts_with(&format!("{id}[")));
            if !matched { continue; }
            let message = format!("{} / {} needs {:.1}px height in a {:.1}px frame (blocks project export until shortened or resized)", measurement.slide_id, measurement.element_id, measurement.measured_height, measurement.height);
            warnings.push(RenderWarning::on_slide("TEXT_OVERFLOW", page, measurement.element_id, message));
        }
    }
    Ok(warnings)
}
