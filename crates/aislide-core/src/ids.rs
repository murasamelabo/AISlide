//! Which slide IDs a deck can still give. What is said about a slide elsewhere, such as a review comment, names it by its ID, so the ID of a slide
//! that went never becomes that of another one.
use crate::{model::{Deck, valid_text}, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// How many names of removed slides a document keeps. The oldest leave first, and only these can come again.
const MAX_RETIRED: usize = 1024;
/// Above this, an ID like `s12` is an ordinary name.
const MAX_NUMBER: u64 = 999_999_999;

/// The IDs of slides that are gone. They stand beside the revision of a document, outside the content that an undo brings back, and do not enter its hash.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ids {
    /// The highest number of a removed slide with an ID like `s12` or `i12`. All numbers up to it are used up.
    pub last: u64,
    /// The other IDs of removed slides, the newest last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub retired: Vec<String>,
}

/// The number of an ID like `s12` or `i12`. Any other form is a name.
fn number(id: &str) -> Option<u64> {
    let digits = id.strip_prefix(['s', 'i'])?;
    if digits.starts_with('0') || !digits.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
    digits.parse().ok().filter(|number| *number <= MAX_NUMBER)
}

impl Ids {
    pub fn is_empty(&self) -> bool { self.last == 0 && self.retired.is_empty() }

    pub(crate) fn check(&self) -> Result<()> {
        if self.last > MAX_NUMBER || self.retired.len() > MAX_RETIRED { return Err(Error::Limit("record of the IDs of removed slides".into())); }
        self.retired.iter().try_for_each(|id| valid_text(id, 80))
    }

    /// Whether `id`, which no slide has now, was or may have been that of a removed one.
    pub(crate) fn gone(&self, id: &str) -> bool {
        number(id).map_or_else(|| self.retired.iter().any(|retired| retired == id), |number| number <= self.last)
    }

    /// Refuses `id` for a new slide if it is `gone`.
    pub(crate) fn refuse(&self, id: &str) -> Result<()> {
        if !self.gone(id) { return Ok(()); }
        let why = if number(id).is_some() { format!("the numbers up to s{} are used up by slides that were removed", self.last) } else { "a slide that was removed had it".into() };
        Err(Error::Conflict(format!("SLIDE_ID_RETIRED: slide ID {id} cannot be given to another slide: {why}, and what was said about that slide, such as review comments, would go to the new one. Choose another ID, or leave id out in edit_slides to get a new one. Undo brings a removed slide back with its ID")))
    }

    /// An ID that no slide of `deck` has or had.
    pub(crate) fn mint(&self, deck: &Deck) -> Result<String> {
        let top = deck.slides.iter().filter_map(|slide| number(&slide.id)).fold(self.last, u64::max);
        if top >= MAX_NUMBER { return Err(Error::Limit("no slide number is left; give the slide an id".into())); }
        Ok(format!("s{}", top + 1))
    }

    pub(crate) fn retire(&mut self, id: &str) {
        if let Some(number) = number(id) { self.last = self.last.max(number); }
        else if !self.retired.iter().any(|retired| retired == id) { self.retired.push(id.to_owned()); }
        if self.retired.len() > MAX_RETIRED { self.retired.drain(..self.retired.len() - MAX_RETIRED); }
    }

    /// Takes in what became of the slides `before`: those that `now` has no more are gone, and one that an undo or a redo has brought back is not.
    pub(crate) fn follow<'a>(&mut self, before: impl Iterator<Item = &'a String>, now: &Deck) {
        let live: BTreeSet<&str> = now.slides.iter().map(|slide| slide.id.as_str()).collect();
        self.retired.retain(|id| !live.contains(id.as_str()));
        for id in before { if !live.contains(id.as_str()) { self.retire(id); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(ids: &[&str]) -> Deck {
        let mut deck = crate::editing::create("ids".into(), "IDs".into()).unwrap().deck;
        deck.slides = ids.iter().map(|id| { let mut slide = deck.slides[0].clone(); slide.id = (*id).into(); slide }).collect();
        deck
    }

    #[test]
    fn only_a_letter_and_a_plain_number_is_a_number() {
        for (id, expected) in [("s1", Some(1)), ("i12", Some(12)), ("s999999999", Some(MAX_NUMBER)), ("s1000000000", None), ("s", None), ("s0", None), ("s01", None), ("s+1", None), ("s1a", None), ("S1", None), ("slide-1", None), ("", None), ("s99999999999999999999999", None)] {
            assert_eq!(number(id), expected, "{id}");
        }
    }

    #[test]
    fn a_new_id_is_above_every_number_that_is_or_was() {
        let ids = Ids { last: 4, retired: vec!["cover".into()] };
        assert_eq!(ids.mint(&deck(&["slide-1", "s2"])).unwrap(), "s5");
        assert_eq!(ids.mint(&deck(&["s6", "i9", "s010"])).unwrap(), "s10");
        assert!(matches!(ids.mint(&deck(&["s999999999"])), Err(Error::Limit(_))));
    }

    #[test]
    fn the_oldest_names_leave_a_full_record_and_no_number_does() {
        let mut ids = Ids::default();
        ids.retire("s7");
        for index in 0..=MAX_RETIRED { ids.retire(&format!("name-{index}")); }
        ids.retire("name-5");
        assert_eq!((ids.retired.len(), ids.retired.first().unwrap().as_str(), ids.retired.last().unwrap().as_str()), (MAX_RETIRED, "name-1", "name-1024"));
        assert!(!ids.gone("name-0") && ids.gone("name-1") && ids.gone("s7") && ids.gone("i3") && !ids.gone("s8"));
        ids.check().unwrap();
        ids.retired.push("one more".into());
        assert!(matches!(ids.check(), Err(Error::Limit(_))));
    }

    #[test]
    fn a_slide_that_comes_back_is_not_gone() {
        let mut ids = Ids::default();
        ids.follow(["cover".to_owned(), "s2".to_owned(), "end".to_owned()].iter(), &deck(&["s2"]));
        assert_eq!(ids, Ids { last: 0, retired: vec!["cover".into(), "end".into()] });
        ids.follow(["s2".to_owned()].iter(), &deck(&["cover"]));
        assert_eq!(ids, Ids { last: 2, retired: vec!["end".into()] });
    }
}
