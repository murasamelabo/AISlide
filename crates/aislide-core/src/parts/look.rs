//! How the boxes of a part look: like the cards of the design of its slide.
use super::{boxes, diagrams::centered, signals, PartSpec};
use crate::{design::Design, design_tokens::{CardStyle, Surface}, Error, Result};
use serde::{Deserialize, Serialize};
use std::cell::Cell;

/// What a box of a part is: that of the cards of a design (`design_tokens::Surface`), or what it was in every design of earlier versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartSurface {
    /// A line in an accent color along one edge of each box, and words high in the boxes of `diagrams`. Only a part that an earlier version drew
    /// still has it.
    EdgeLine,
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

/// The look of the boxes of a part. `radius` is that of their corners, in pixels. `EdgeLine` also stands for the colors that good and bad values
/// had in earlier versions (`signals`).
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
    /// What a part without a recorded look was drawn with.
    pub(crate) const EDGE_LINE: Self = Self { surface: PartSurface::EdgeLine, radius: 0.0 };

    /// The look of the cards on the slides of `deck`, for a part that is drawn `factor` times smaller than it will stand there.
    pub(crate) fn on(deck: &crate::model::Deck, factor: f64) -> Self {
        let canvas = crate::layout_patterns::Canvas { width: deck.width, height: deck.height };
        Self::of(deck.design.as_ref(), 720.0 * crate::design_tokens::scale(canvas) / factor)
    }

    /// The look of the cards on slides of `design` that are `height` px high.
    pub(crate) fn of(design: Option<&Design>, height: f64) -> Self { Self::from(&CardStyle::new(crate::design_presets::surface_of(design, height), 0.0)) }

    /// Whether another look makes another drawing of a part.
    fn matters(spec: &PartSpec) -> bool { boxes::draws(spec) || signals::shown(&spec.data) || centered::applies(spec) }

    /// The look for the drawing that replaces a part with this record: its own, so that an update changes what the definition changes. A part
    /// that has none because it looks alike with all of them takes that of the `cards` of its slide when it becomes another preset.
    pub(crate) fn kept(spec: &PartSpec, recorded: Option<Self>, cards: Self) -> Self { recorded.unwrap_or(if Self::matters(spec) { Self::EDGE_LINE } else { cards }) }

    /// What the record of a part says about its look: nothing where the preset looks alike in every design, and nothing for the look that a
    /// record without one stands for.
    pub(crate) fn recorded(self, spec: &PartSpec) -> Option<Self> { (self.surface != PartSurface::EdgeLine && Self::matters(spec)).then_some(self) }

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
