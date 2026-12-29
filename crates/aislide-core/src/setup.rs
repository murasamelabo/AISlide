//! What a new presentation begins with, and what a report that is made anew gets: a design, a theme and a font. Which design a deck has when nobody names one is decided here and nowhere else.
use crate::{design::{apply_theme, Design, Theme, ThemeFonts}, design_presets::{apply_with_warnings, is_of, is_plain}, document::Document, editing::{blank, plain_deck}, export_static::RenderWarning, model::{valid_text, Deck}, restage::{redesign, Cause}, Error, Result};
use serde::{Deserialize, Serialize};

/// The design preset of a new deck for which none is named. Without one a report has the fixed layouts, and a presentation without a report the plain design.
pub const DEFAULT: Option<&str> = None;

/// Instead of a preset, the plain design. Only a presentation without a report can have it.
pub const PLAIN: &str = "none";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Setup {
    /// See `design_presets`.
    #[serde(skip_serializing_if = "Option::is_none")] pub design_preset: Option<String>,
    /// Takes the place of the theme of the design.
    #[serde(skip_serializing_if = "Option::is_none")] pub theme: Option<Theme>,
    /// Takes the place of all fonts of the theme.
    #[serde(skip_serializing_if = "Option::is_none")] pub font_family: Option<String>,
}

impl Setup {
    /// With the default where no design is named.
    fn or_default(&self) -> Self { Self { design_preset: self.design_preset.clone().or_else(|| DEFAULT.map(str::to_owned)), ..self.clone() } }

    pub(crate) fn says_nothing(&self) -> bool { self.design_preset.is_none() && self.theme.is_none() && self.font_family.is_none() }

    /// The theme that a deck with this design gets, or none if it keeps its own.
    fn theme_on(&self, design: Option<&Design>) -> Result<Option<Theme>> {
        let Some(font) = &self.font_family else { return Ok(self.theme.clone()); };
        valid_text(font, 100)?;
        if font.trim().is_empty() || font.chars().any(char::is_control) { return Err(Error::Invalid("font_family must be a nonempty font name without control characters".into())); }
        let theme = self.theme.clone().or_else(|| design.map(|design| design.theme.clone())).unwrap_or_default();
        Ok(Some(Theme { fonts: ThemeFonts::new(font.clone(), font.clone(), font.clone(), font.clone()), ..theme }))
    }

    /// Gives a deck the design, then the theme, then the font that are named here, and tells which texts have too little room in the design.
    pub(crate) fn dress(&self, mut deck: Deck) -> Result<(Deck, Vec<RenderWarning>)> {
        let mut warnings = Vec::new();
        if let Some(preset) = &self.design_preset { (deck, warnings) = apply_with_warnings(deck, preset)?; }
        if let Some(theme) = self.theme_on(deck.design.as_ref())? { deck = apply_theme(deck, theme)?; }
        Ok((deck, warnings))
    }

    /// `dress` for the slides of a document as somebody has left them, with all that another design does to these (`restage::redesign`).
    pub(crate) fn redress(&self, document: &Document) -> Result<(Deck, Vec<RenderWarning>)> {
        let cause = if self.design_preset.is_some() { Cause::Preset } else { Cause::Theme };
        redesign(document.deck.clone(), document.origin.as_ref(), &document.parts, true, cause, |deck| self.dress(deck))
    }

    /// `dress` for a deck without slides. A design and a theme are applied to slides, so it has one meanwhile.
    fn dress_shell(&self, shell: Deck) -> Result<Deck> {
        let mut deck = self.dress(Deck { slides: vec![blank("slide-1".into(), "Blank".into(), None)], ..shell })?.0;
        deck.slides.clear();
        Ok(deck)
    }

    /// The deck of a new report, without its slides.
    pub fn shell(&self) -> Result<Deck> {
        let setup = self.or_default();
        let plain = Deck { slides: Vec::new(), ..plain_deck(String::new()) };
        if setup.says_nothing() { Ok(Deck { design: None, ..plain }) } else { setup.dress_shell(plain) }
    }

    /// The same for the report of `deck`, which keeps its own design unless it is a plain one or another is named, with what of this setup is new to it: that is nothing if the deck stays as it is.
    pub(crate) fn shell_like(&self, deck: &Deck) -> Result<(Deck, Setup)> {
        let (own, shell) = (deck.design.as_ref(), crate::report::shell(deck));
        let mut chosen = if own.is_none_or(is_plain) { self.or_default() } else { self.clone() };
        chosen.design_preset = chosen.design_preset.filter(|preset| !own.is_some_and(|design| is_of(design, preset)));
        let kept = |mut theme: Theme| own.is_some_and(|design| { theme.fonts.after_edit(&design.theme.fonts); theme == design.theme });
        if chosen.design_preset.is_none() && chosen.theme_on(own)?.is_none_or(kept) { return Ok((shell, Self::default())); }
        Ok((chosen.dress_shell(shell)?, chosen))
    }

    /// A deck with one empty slide.
    pub(crate) fn first_page(&self, title: String) -> Result<Deck> {
        let mut setup = self.or_default();
        if setup.design_preset.as_deref() == Some(PLAIN) { setup.design_preset = None; }
        Ok(setup.dress(plain_deck(title))?.0)
    }
}

/// A presentation in the theme of a theme file.
pub(crate) fn themed(id: String, theme: Theme) -> Result<Document> {
    let mut deck = Setup { theme: Some(theme.clone()), ..Default::default() }.first_page(theme.name.clone())?;
    // The file says which fonts it leaves open. An edit would name them.
    if let Some(design) = &mut deck.design { design.theme = theme; }
    crate::document::create(id, deck, Vec::new(), Vec::new(), None)
}
