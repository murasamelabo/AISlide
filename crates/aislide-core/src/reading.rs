//! Which reading of its file a deck holds.
//!
//! A document carries the presentation that it was opened from. Every check and every export reads that file again and compares, so a
//! reading stays as it is once a version with it is out. A better one gets the next number, and the document says which one made it
//! (`ImportedOrigin::reading`).
//!
//! 1. A text, a shape and a background are as they state it themselves, or as the placeholder of the layout has it that AISlide wrote.
//! 2. They also have what they take from the theme, the master and the layout (issues 168, 171, 172 and 173): text styles, changed theme
//!    colors, the styles of shapes, backgrounds, frames of placeholders, and the page in its own size. Lists have the room for their numbers
//!    and levels, bullets their colors, presets the text areas and the proportions that the standard gives them, and charts their look.
//!
//! Both give the same deck for most files that AISlide wrote. Such a document says nothing, and older versions read it. It names the second reading
//! too where the file has something for the words of a table that the deck does not have (`table_origins`): the versions before leave that at its place
//! when the rows and the columns of the table change.

use std::cell::Cell;

/// The reading of documents that do not name one.
pub(crate) fn first() -> u8 { 1 }
pub(crate) fn is_first(reading: &u8) -> bool { *reading == first() }
/// The reading of files that are opened now.
pub(crate) const CURRENT: u8 = 2;

/// How the deck of a document stands to its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reading {
    /// The second reading, or a file for which both are the same.
    Second,
    /// The first reading, where the second one is another deck. Only what differs from the first is an edit.
    First,
    /// `First`, written as the versions wrote an edit that knew no other reading.
    WrittenBefore,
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
