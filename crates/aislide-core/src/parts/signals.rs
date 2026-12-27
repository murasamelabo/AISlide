//! The colors that say how a value is doing. The accent colors of a design say nothing about that by their place: in some designs the first one
//! is a red, and in most the second one is a green.
use super::{business::KPI_BAD_ACCENT, look::{current, PartSurface}, PartData};
use crate::{chart_style::lightness, design::{hue, resolve_color, Theme}};

const ACCENTS: [&str; 6] = ["@accent1", "@accent2", "@accent3", "@accent4", "@accent5", "@accent6"];
/// How far the color of a good value is from the red of a bad one, in degrees of their hue. A gray is no neighbor of a red.
const APART: f64 = 45.0;
const GRAY: f64 = 0.1;
/// From an orange to a yellow, in degrees.
const WARM: std::ops::RangeInclusive<f64> = 30.0..=65.0;
/// From a green that is nearly a blue to a violet, in degrees.
const COOL: std::ops::RangeInclusive<f64> = 160.0..=270.0;
/// Two colors whose hues are closer than this, in degrees, look alike as pale tints.
const ALIKE: f64 = 30.0;
/// How much lighter or darker one color is than another that nobody takes for it.
const STEPS: f64 = 15.0;
/// For a theme that has no such color of its own. Beside any other color one of the grays is lighter or darker enough.
const BLUE: &str = "2B6CB0";
const PLAIN: [&str; 3] = ["595959", "262626", "767676"];

/// The colors of a good value, of one that needs attention, of a bad one, and of one that is neither good nor bad.
pub(super) struct Signals { pub(super) good: &'static str, pub(super) caution: &'static str, pub(super) bad: &'static str, pub(super) neutral: &'static str }

/// Whether a part says by its colors which values are good and which are bad.
pub(super) fn shown(data: &PartData) -> bool {
    matches!(data, PartData::KpiCards { .. } | PartData::BulletGraphs { .. } | PartData::Variance { .. } | PartData::Heatmap { .. } | PartData::RiskMatrix { .. } | PartData::Journey { .. })
}

/// Whether the part that is being drawn is one of an earlier version, which had the first two accent colors for good and bad. It keeps them.
fn earlier() -> bool { current().surface == PartSurface::EdgeLine }

/// The hue of a color in degrees, and none for a gray.
fn tone(color: &str, theme: &Theme) -> Option<f64> { hue(&resolve_color(color, Some(theme))).filter(|(_, strength)| *strength >= GRAY).map(|(hue, _)| hue) }

/// How far two hues are from each other, in degrees.
fn between(one: f64, other: f64) -> f64 { let apart = (one - other).abs(); apart.min(360.0 - apart) }

/// Whether nobody takes a color for the red of a bad value.
fn apart(color: &str, theme: &Theme) -> bool {
    let bad = tone(KPI_BAD_ACCENT, theme).unwrap_or_default();
    tone(color, theme).is_none_or(|hue| between(hue, bad) >= APART)
}

/// The accent color, or where that is close to the red of a bad value, the first color of the theme that is not. A theme of reds has none.
pub(super) fn good(theme: &Theme) -> &'static str { ACCENTS.into_iter().chain(["@dk2"]).find(|color| apart(color, theme)).unwrap_or(BLUE) }

/// Whether two colors differ in lightness, in strength or in hue, so that nobody takes one for the other.
fn differ(one: &str, other: &str, theme: &Theme) -> bool {
    let [(turn, strength), (other_turn, other_strength)] = [one, other].map(|color| hue(&resolve_color(color, Some(theme))).unwrap_or_default());
    (lightness(one, theme) - lightness(other, theme)).abs() >= STEPS || (strength - other_strength).abs() >= GRAY || strength.min(other_strength) >= GRAY && between(turn, other_turn) >= APART
}

/// The color of the secondary text, or where that says something about a value in this theme, the one of the text.
pub(super) fn neutral(theme: &Theme) -> &'static str {
    let good = good(theme);
    ["@dk2", "@dk1"].into_iter().chain(PLAIN).find(|color| apart(color, theme) && differ(color, good, theme)).unwrap_or(PLAIN[0])
}

/// A yellow or an orange of the theme, the fourth accent color first: most themes have it there.
fn caution(theme: &Theme) -> &'static str {
    std::iter::once("@accent4").chain(ACCENTS).find(|color| tone(color, theme).is_some_and(|hue| WARM.contains(&hue))).unwrap_or("C68B19")
}

/// A blue or a color beside it, from the theme where it has one.
fn cool(theme: &Theme) -> &'static str { ACCENTS.into_iter().find(|color| tone(color, theme).is_some_and(|hue| COOL.contains(&hue))).unwrap_or(BLUE) }

impl Signals {
    pub(super) fn of(theme: &Theme) -> Self {
        if earlier() { return Self { good: "@accent1", caution: "@accent4", bad: "@accent2", neutral: "@dk2" }; }
        Self { good: good(theme), caution: caution(theme), bad: KPI_BAD_ACCENT, neutral: neutral(theme) }
    }

    /// The colors for values above and below a midpoint, the better ones first. Being below an average is not bad by itself, so it has no red,
    /// and the two are told apart by those who do not see the difference between red and green. Where the good color of the theme is a yellow or
    /// an orange as well, the better side has a cool one, because nothing else in the cells says on which side of the midpoint they are.
    pub(super) fn around(theme: &Theme) -> [&'static str; 2] {
        let signals = Self::of(theme);
        if earlier() { return [signals.good, signals.bad]; }
        let alike = tone(signals.good, theme).zip(tone(signals.caution, theme)).is_some_and(|(one, other)| between(one, other) < ALIKE);
        [if alike { cool(theme) } else { signals.good }, signals.caution]
    }
}
