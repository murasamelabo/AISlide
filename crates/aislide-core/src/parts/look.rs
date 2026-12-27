//! How the boxes of a part look: like the cards of the design of its slide.
use super::{boxes, diagrams::centered, signals, PartSpec};
use crate::{design::Design, design_tokens::{CardStyle, Surface}, Error, Result};
use serde::{Deserialize, Serialize};
use std::cell::Cell;

/// What a box of a part is: that of the cards of a design (`design_tokens::Surface`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartSurface {
    /// A pale area.
    Tint,
    /// The color of the page in a thin frame that is alike on all four sides.
    Outline,
    /// No area: white space, and thin gray lines between neighbors.
    Open,
    /// The name on the accent color, and the rest on a pale area below it or beside it.
    Header,
}

const MOST_RADIUS: f64 = 64.0;

/// The look of the boxes of a part. `radius` is that of their corners, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartLook { pub surface: PartSurface, #[serde(default)] pub radius: f64 }

impl Default for PartLook {
    fn default() -> Self { Self::of(None, 720.0) }
}

impl From<&CardStyle> for PartLook {
    fn from(card: &CardStyle) -> Self {
        let surface = match card.surface { Surface::Tint => PartSurface::Tint, Surface::Outline => PartSurface::Outline, Surface::Open => PartSurface::Open, Surface::Header => PartSurface::Header };
        Self { surface, radius: card.radius.min(MOST_RADIUS) }
    }
}

impl PartLook {
    /// The look of the cards on the slides of `deck`, for a part that is drawn `factor` times smaller than it will stand there.
    pub(crate) fn on(deck: &crate::model::Deck, factor: f64) -> Self {
        let canvas = crate::layout_patterns::Canvas { width: deck.width, height: deck.height };
        Self::of(deck.design.as_ref(), 720.0 * crate::design_tokens::scale(canvas) / factor)
    }

    /// The look of the cards on slides of `design` that are `height` px high.
    pub(crate) fn of(design: Option<&Design>, height: f64) -> Self { Self::from(&CardStyle::new(crate::design_presets::surface_of(design, height), 0.0)) }

    /// Whether the record of a part says its look: that of a part with boxes, with colors for good and bad values, or with words in the middle of
    /// their boxes. Only boxes are drawn otherwise in another look.
    fn matters(spec: &PartSpec) -> bool { boxes::draws(spec) || signals::shown(&spec.data) || centered::applies(spec) }

    /// What the record of a part says about its look: nothing where the preset looks alike in every design and has none of those marks.
    pub(crate) fn recorded(self, spec: &PartSpec) -> Option<Self> { Self::matters(spec).then_some(self) }

    pub(crate) fn validate(self) -> Result<Self> {
        if self.radius.is_finite() && (0.0..=MOST_RADIUS).contains(&self.radius) { Ok(self) } else { Err(Error::Invalid("part look: radius must be 0-64px".into())) }
    }
}

thread_local! { static LOOK: Cell<Option<PartLook>> = const { Cell::new(None) }; }

struct RestoreLook(Option<PartLook>);
impl Drop for RestoreLook { fn drop(&mut self) { LOOK.with(|look| look.set(self.0)); } }

/// Runs `render` for parts whose boxes look like `look`.
pub(crate) fn with_look<T>(look: PartLook, render: impl FnOnce() -> T) -> T {
    let _restore = RestoreLook(LOOK.with(|current| current.replace(Some(look))));
    render()
}

/// The look that `with_look` announced; outside it that of a deck without a design of ours.
pub(crate) fn current() -> PartLook { LOOK.with(Cell::get).unwrap_or_default() }
