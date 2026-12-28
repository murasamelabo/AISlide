//! Which reading of its file a deck holds.
//!
//! A document carries the presentation that it was opened from. Every check and every export reads that file again and compares, so a
//! reading stays as it is once a version with it is out. A better one gets the next number, and the document says which one made it
//! (`ImportedOrigin::reading`).
//!
//! 1. A text, a shape and a background are as they state it themselves, or as the placeholder of the layout has it that AISlide wrote.
//! 2. They also have what they take from the theme, the master and the layout (issues 168, 171, 172 and 173): text styles, changed theme
//!    colors, the styles of shapes, backgrounds, frames of placeholders, and the page in its own size. Lists have the room for their numbers
//!    and levels, bullets their colors, presets the text areas and the proportions that the standard gives them, and charts their look. A text
//!    for which nobody states a line spacing has single lines.
//! 3. A picture with round corners or another mask also has the proportions of that mask which the file states (`shaped`). Everything else is as in the
//!    second reading, and a document names the third one only for a file with such a picture.
//!
//! All give the same deck for most files that AISlide wrote. Such a document says nothing, and older versions read it. It names the second reading
//! too where the file has something for the words of a table that the deck does not have (`table_origins`): the versions before leave that at its place
//! when the rows and the columns of the table change.

use crate::{model::{element_list, Deck, Element}, Error, Result};
use std::cell::Cell;

/// The reading of documents that do not name one.
pub(crate) fn first() -> u8 { 1 }
pub(crate) fn is_first(reading: &u8) -> bool { *reading == first() }
/// The reading of files that are opened now.
pub(crate) const CURRENT: u8 = 3;

/// The reading that a document names whose file the first one reads as another deck.
pub(crate) fn named(deck: &Deck) -> u8 { if shaped(deck) { CURRENT } else { 2 } }

/// Whether a deck that was read from a file has a picture with proportions of its own, which the second reading leaves out.
fn shaped(deck: &Deck) -> bool {
    let templates = deck.design.iter().flat_map(|design| design.masters.iter().map(|master| &master.elements).chain(design.layouts.iter().map(|layout| &layout.elements)));
    deck.slides.iter().map(|slide| &slide.elements).chain(templates).flat_map(|elements| element_list(elements))
        .any(|element| matches!(element, Element::Picture { visual: Some(visual), .. } if !visual.adjustments.is_empty()))
}

/// Refuses a document whose reading this version does not have. To take its deck for one of another reading would write what the two make of the file
/// differently into that file, as if somebody had edited it.
pub(crate) fn check(reading: u8, file: &crate::origin_cache::Origin) -> Result<()> {
    if !(1..=CURRENT).contains(&reading) { return Err(Error::Unsupported("the document reads its original file in a way that this version of AISlide does not know; open it with the version that saved it, or a later one".into())); }
    if reading == 2 && shaped(&file.native_for(Reading::Second)?.1.deck) {
        return Err(Error::Unsupported("the document was saved by an earlier version of AISlide, which did not read how round the corners of the pictures in its file are; open the PPTX file again".into()));
    }
    Ok(())
}

/// How the deck of a document stands to its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    /// The second or the third reading, or a file for which all are the same.
    Second,
    /// The first reading, where the second one is another deck. Only what differs from the first is an edit.
    First,
}

impl Reading {
    pub(crate) fn of(origin: &crate::document::ImportedOrigin) -> Self { if is_first(&origin.reading) { Self::First } else { Self::Second } }
}

thread_local! { static FIRST: Cell<bool> = const { Cell::new(false) }; }

/// While one of these lives, this thread saves a deck of the first reading whose file the second one reads as another deck. The file has its
/// lists with the indents of the versions that made such decks, and the insets and the adjustments of its shapes mean what they meant there.
pub(crate) struct OfFirst(bool);

impl OfFirst { pub(crate) fn begin() -> Self { Self(FIRST.with(|first| first.replace(true))) } }

impl Drop for OfFirst { fn drop(&mut self) { FIRST.with(|first| first.set(self.0)); } }

pub(crate) fn of_first() -> bool { FIRST.with(Cell::get) }

thread_local! { static TOUCHED: Cell<bool> = const { Cell::new(false) }; }

/// Notes that a rule of the second reading applied where the first one may give something else. Whoever reads an element asks for it
/// (`touching`) and compares the two readings of that element then: comparing every element would read each file twice.
pub(crate) fn touch() { TOUCHED.with(|touched| touched.set(true)); }

/// What `read` gives, and whether `touch` was called for it.
pub(crate) fn touching<T>(read: impl FnOnce() -> T) -> (T, bool) {
    let before = TOUCHED.with(|touched| touched.replace(false));
    let value = read();
    (value, TOUCHED.with(|touched| touched.replace(before)))
}
