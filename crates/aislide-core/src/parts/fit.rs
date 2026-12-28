use super::briefing::label;
use super::{PartOverflow, PartSpec, TextHint};
use crate::{design::Theme, model::{Element, TextFormat}, rich_text::{line_height, RichParagraph, Spacing}, Error, Result};
use std::collections::HashMap;

/// The sizes at which the text of a native preset ends up, and the room that text takes there. A caller that raises and spaces the text of
/// a finished part and fits the part to its own frame says so through `super::text_hint` (guided creation). A preset that asks here lays
/// its boxes out for that text on day one. Lengths are on the canvas of the preset; a size that `size` returns is one of the finished slide.
#[derive(Clone, Copy)]
pub(super) struct Fit<'a> { hint: Option<TextHint>, scale: [f64; 2], theme: &'a Theme }

/// A place for one text of a preset: what the messages call the text, where it is in the spec, the room it has, and what changes that room.
pub(super) struct Room<'a> {
    pub(super) what: &'a str,
    pub(super) pointer: String,
    pub(super) size: f64,
    pub(super) bold: bool,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) advice: &'a str,
}

/// Frames are measured as `f32`; hundredths of a pixel keep the geometry free of that width's noise, rounded up so nothing loses room.
pub(super) fn round(value: f64) -> f64 { (value * 100.0 - 1e-6).ceil() / 100.0 }

pub(super) fn pixels(size: f64) -> f64 { (size * 10.0).round() / 10.0 }

pub(super) fn plural(count: usize) -> &'static str { if count == 1 { "" } else { "s" } }

/// A text of the author inside a sentence of the alternative text: on one line, and without a full stop of its own.
pub(super) fn clause(value: &str) -> String { value.replace('\n', " ").trim_end_matches(['。', '.']).to_owned() }

/// What a figure needs in height and what its frame leaves for it. `broken` counts what a reader stumbles over in its texts: names that take a
/// second line without a space to break at (`Fit::breaks`), and line ends that divide a word or leave a character alone (`Fit::poor`). `size`
/// is the size of those texts, and `refusals` has the ones without any room.
#[derive(Default)]
pub(super) struct Need { pub(super) height: f64, pub(super) available: f64, pub(super) broken: usize, pub(super) size: f64, pub(super) refusals: Vec<PartOverflow> }

impl Need {
    pub(super) fn fits(&self) -> bool { self.refusals.is_empty() && self.height <= self.available + 0.01 }
}

/// The least size at which `largest` looks for fewer broken texts than at `first`, the first size that fits: a fifth smaller, or the usual
/// size of a body text where that is less.
pub(super) fn least_size(first: f64) -> f64 { (first * 0.8).min(18.0) }

/// A text on one line gets the room of a font that runs this much wider than the one measured here. PowerPoint and the browser may set the
/// theme's font where this machine has a substitute, and a second line would have no height.
const WIDER: f64 = 1.1;
/// The room of such a text where a full row has no more to give.
pub(super) const EXACT: f64 = 1.02;

/// The plan with the first of `sizes` that leaves the frame a little air, otherwise the one with the last size, whether it fits or not. The
/// sizes go from the largest to the smallest, so that a figure with few entries has the larger text. Where texts are broken at that size, one
/// of the next sizes is taken if fewer are broken there: a word in one piece reads faster than a larger one in two.
pub(super) fn largest<S: Copy, P>(sizes: &[S], plan: impl Fn(S) -> Result<(P, Need)>) -> Result<(P, Need)> {
    let mut found: Option<(P, Need)> = None;
    let mut last = None;
    let (mut least, mut before) = (0.0, f64::INFINITY);
    for (index, size) in sizes.iter().enumerate() {
        if found.as_ref().is_some_and(|(_, need)| need.broken == 0) { break; }
        let (planned, need) = plan(*size)?;
        // Where the sizes begin again with a larger one, another arrangement of the figure follows, which is worse than the first that fits.
        if found.is_some() && !(least..=before).contains(&need.size) { break; }
        before = need.size;
        // A typeface can need a little more room than the measure here: a frame that is full to the pixel would overflow in PowerPoint.
        let air = if index + 1 == sizes.len() { 1.0 } else { 1.06 };
        if need.refusals.is_empty() && need.height * air <= need.available + 0.01 {
            if found.is_none() { least = least_size(need.size); }
            if found.as_ref().is_none_or(|(_, best)| need.broken < best.broken) { found = Some((planned, need)); }
        } else { last = Some((planned, need)); }
    }
    found.or(last).ok_or_else(|| crate::Error::Invalid("a figure needs a text size".into()))
}

/// The heights of rows that share the room they leave, each up to its limit. What remains stays free.
pub(super) fn share(needs: &[f64], limits: &[f64], available: f64) -> Vec<f64> {
    let mut heights = needs.to_vec();
    let mut free = available - needs.iter().sum::<f64>();
    while free > 0.5 {
        let open: Vec<usize> = (0..heights.len()).filter(|index| heights[*index] + 0.01 < limits[*index]).collect();
        if open.is_empty() { break; }
        let part = free / open.len() as f64;
        for index in open { let more = part.min(limits[index] - heights[index]); heights[index] += more; free -= more; }
    }
    heights
}

/// `needs` as rows of one height where that fits, because such rows read as a table; otherwise each row keeps what it needs.
pub(super) fn even(needs: &[f64], available: f64) -> Vec<f64> {
    let tallest = needs.iter().copied().fold(0.0, f64::max);
    if tallest * needs.len() as f64 <= available + 0.01 { vec![tallest; needs.len()] } else { needs.to_vec() }
}

/// The steps of `sizes` that a part may take. The first one is for a part without a title of its own: text below a title stays smaller than
/// the title.
pub(super) fn below_title<'s, S>(spec: &PartSpec, sizes: &'s [S]) -> &'s [S] {
    if spec.layout.as_ref().is_none_or(|layout| layout.show_title) { &sizes[1..] } else { sizes }
}

/// What a message about text that does not fit ends with: the setting that decides the size where authoring raises it.
pub(super) const LOWER: &str = "where authoring raises the text size, lower authoring.body_font_min";

/// The size of the first words of a paragraph, which its bullet has as well.
fn own_size(paragraph: &RichParagraph) -> f64 { paragraph.runs.first().and_then(|run| run.style.font_size).unwrap_or(16.0) }

impl<'a> Fit<'a> {
    pub(super) fn new(theme: &'a Theme) -> Self {
        let hint = super::text_hint();
        Self { hint, scale: hint.map_or([1.0, 1.0], |hint| [hint.horizontal, hint.vertical]), theme }
    }

    pub(super) fn theme(&self) -> &'a Theme { self.theme }

    /// `size` as it ends up: the fit scales text by the smaller factor before the caller raises it to its floor.
    pub(super) fn size(&self, size: f64) -> f64 { self.hint.map_or(size, |hint| hint.floor.max(size * self.scale[0].min(self.scale[1]))) }

    /// The factor for the indents of a text of `size` (`guided::settle_indents`).
    fn indented(&self, size: f64) -> f64 { crate::rich_text::indent_factor(size, self.size(size), self.scale[0].min(self.scale[1])) }

    /// `value` px of the finished slide as a height and as a width on the canvas.
    pub(super) fn tall(&self, value: f64) -> f64 { value / self.scale[1] }
    pub(super) fn wide(&self, value: f64) -> f64 { value / self.scale[0] }

    /// The height on the finished slide of `value` px on the canvas.
    pub(super) fn finished_height(&self, value: f64) -> f64 { value * self.scale[1] }

    /// `value` px of the finished slide as the exact distance of lines, in hundredths of a point: the fit scales it with the text.
    pub(super) fn points(&self, value: f64) -> u32 { (value / self.scale[0].min(self.scale[1]) * 75.0).round() as u32 }

    /// The canvas length of a round marker that is `value` px wide on the finished slide: markers are fitted by the smaller factor on both
    /// axes (`aspect::is_marker`), so that they stay round.
    pub(super) fn marker(&self, value: f64) -> f64 { round(value / self.scale[0].min(self.scale[1])) }

    /// The padding inside a painted card: `least`, and never less than what preflight asks of a card on the finished slide.
    pub(super) fn padding(&self, least: f64) -> [f64; 2] {
        let floor = crate::graphs::MINIMUM_PADDING + 0.5;
        [least.max(self.wide(floor)), least.max(self.tall(floor))]
    }

    /// `paragraphs` with the sizes and the spacing that the text ends up with (`author_text` in guided creation).
    fn finished(&self, paragraphs: &[RichParagraph]) -> Vec<RichParagraph> {
        let mut paragraphs = paragraphs.to_vec();
        let Some(hint) = self.hint else { return paragraphs; };
        let percent = |share: f64| Some(Spacing::Percent((share * 100_000.0).round() as u32));
        let last = paragraphs.len().saturating_sub(1);
        for (index, paragraph) in paragraphs.iter_mut().enumerate() {
            let indented = self.indented(own_size(paragraph));
            crate::rich_text::scale_indents(paragraph, indented);
            crate::rich_text::scale_distances(paragraph, self.scale[0].min(self.scale[1]));
            for run in &mut paragraph.runs { run.style.font_size = run.style.font_size.map(|size| self.size(size)); }
            paragraph.line_spacing = Some(hint.line_spacing);
            paragraph.space_after = percent(if index == last { 0.0 } else { hint.paragraph_spacing });
        }
        paragraphs
    }

    /// The height that `paragraphs` take on lines `width` wide, measured as the layout check measures them. A pixel of slack keeps the
    /// check's rounding off the frame. A part is checked as it is drawn and again when it is finished, so the text has room both times.
    pub(super) fn height(&self, paragraphs: &[RichParagraph], width: f64) -> Result<f64> {
        let measure = |paragraphs: Vec<RichParagraph>, width: f64, spaced: Option<Spacing>| -> Result<f64> {
            let Some((size, bold)) = paragraphs.first().and_then(|paragraph| paragraph.runs.first()).map(|run| (run.style.font_size.unwrap_or(16.0), run.style.bold.unwrap_or(false))) else { return Ok(0.0); };
            let plain = crate::rich_text::plain_text(&paragraphs);
            let format = TextFormat { font_family: Some("@minor".into()), paragraphs, ..TextFormat::default() };
            // A caller that spaces the text gives its frame at least one line of that spacing; a lower frame would grow over what follows it.
            Ok(crate::layout::text_height(&plain, width, size, bold, &format, self.theme)?.max(spaced.map_or(0.0, |spacing| size * line_height(1.0, Some(spacing), 0.0))) + 1.0)
        };
        let drawn = measure(paragraphs.to_vec(), width, None)?;
        let Some(hint) = self.hint else { return Ok(round(drawn)); };
        Ok(round(drawn.max(measure(self.finished(paragraphs), width * self.scale[0], Some(hint.line_spacing))? / self.scale[1])))
    }

    /// The height of one line of text at `size`.
    pub(super) fn line(&self, size: f64, bold: bool) -> Result<f64> { self.height(&label("\u{3042}Ag", size, "@dk1", bold), 4096.0) }

    /// Whether `value` takes more than one line on `width` and has no space to break at. Japanese then breaks where the line ends, which is
    /// mostly in the middle of a word.
    pub(super) fn breaks(&self, value: &str, size: f64, bold: bool, width: f64) -> Result<bool> {
        Ok(!value.is_empty() && !value.contains(char::is_whitespace) && self.height(&label(value, size, "@dk1", bold), width)? > 1.5 * self.line(size, bold)?)
    }

    /// `paragraphs` measured character by character, at the size that they end up with. A bullet stands in the indent, so the first line of its
    /// paragraph has as much room as the others.
    fn measured(&self, paragraphs: &[RichParagraph]) -> Result<Vec<super::lines::Paragraph>> {
        let format = TextFormat { font_family: Some("@minor".into()), ..TextFormat::default() };
        let mut known: HashMap<(char, u64, bool), f64> = HashMap::new();
        let mut output = Vec::new();
        for paragraph in paragraphs {
            let own = own_size(paragraph);
            let (mut text, mut advances, mut tallest) = (String::new(), Vec::new(), 1.0_f64);
            for run in &paragraph.runs {
                let (size, bold) = (self.size(run.style.font_size.unwrap_or(own)), run.style.bold.unwrap_or(false));
                let ruler = crate::layout::Ruler::new(size, bold, &format, self.theme);
                let measure = |value: &str| Ok::<f64, Error>(ruler.width(value)? / self.scale[0]);
                for character in run.text.chars() {
                    let key = (character, size.to_bits(), bold);
                    if !known.contains_key(&key) {
                        // A space at the end of a line has no width, so it is measured between two letters.
                        let advance = if character.is_whitespace() { (measure(&format!("n{character}n"))? - measure("nn")?).max(0.0) } else { measure(&character.to_string())? };
                        known.insert(key, advance);
                    }
                    advances.push(known[&key]);
                }
                text.push_str(&run.text);
                tallest = tallest.max(size / self.scale[0]);
            }
            output.push(super::lines::Paragraph::new(&text, advances, tallest, f64::from(paragraph.margin_left.unwrap_or(0)) / 9525.0 * self.indented(own) / self.scale[0]));
        }
        Ok(output)
    }

    /// Whether one of `paragraphs` needs a second line on `width`.
    fn wraps(&self, paragraphs: &[RichParagraph], width: f64) -> Result<bool> { Ok(self.height(paragraphs, width)? > self.height(paragraphs, 20_000.0)? + 0.5) }

    /// The width, at least three fifths of `width`, on which `paragraphs` take as many lines as on `width` and each line ends where a reader
    /// would pause; the lines of centered text are about equally long as well. With it, how many line ends stay poor even there.
    pub(super) fn settled(&self, paragraphs: &[RichParagraph], width: f64, centered: bool) -> Result<(f64, usize)> {
        let measured = self.measured(paragraphs)?;
        let mut settled = width;
        if let Some([least, most]) = super::lines::range(&measured, width, centered) {
            // In the middle of the range a font that runs a little wider or narrower in PowerPoint still ends the lines at the same places.
            let snug = round(if most.is_finite() { (least + most.min(width)) / 2.0 } else { (least * WIDER + 2.0).max(width * 0.6).min(width) });
            if self.height(paragraphs, snug)? <= self.height(paragraphs, width)? + 0.5 { settled = snug; }
        }
        Ok((settled, super::lines::poor(&measured, settled)))
    }

    /// What a frame of `width` gives up for lines that end well (`settled`); nothing where no paragraph needs a second line.
    pub(super) fn slack(&self, paragraphs: &[RichParagraph], width: f64, centered: bool) -> Result<f64> {
        Ok(if self.wraps(paragraphs, width)? { width - self.settled(paragraphs, width, centered)?.0 } else { 0.0 })
    }

    /// How many line ends of `paragraphs` make a reader stumble in a frame of `width` that gives up its slack: those that divide a word, and
    /// last lines of only a character or two.
    pub(super) fn poor(&self, paragraphs: &[RichParagraph], width: f64, centered: bool) -> Result<usize> {
        Ok(if self.wraps(paragraphs, width)? { self.settled(paragraphs, width, centered)?.1 } else { 0 })
    }

    /// Whether a word of `value` is longer than a line of `width`, so that it is divided wherever the line ends.
    pub(super) fn overruns(&self, value: &str, size: f64, bold: bool, width: f64) -> Result<bool> {
        Ok(super::lines::overrun(&self.measured(&label(value, size, "@dk1", bold))?, width) > 0)
    }

    /// The width of a frame in which the name `value` divides no word, on one line or on two.
    pub(super) fn least(&self, value: &str, size: f64, bold: bool) -> Result<f64> {
        let measured = self.measured(&label(value, size, "@dk1", bold))?;
        Ok(measured.first().map_or(0.0, |paragraph| round(super::lines::least(paragraph) * EXACT + 2.0)))
    }

    /// What `value` takes on one line, as it is drawn and as it is finished.
    fn extent(&self, value: &str, size: f64, bold: bool) -> Result<f64> {
        let format = TextFormat { font_family: Some("@minor".into()), ..TextFormat::default() };
        let measure = |size: f64| crate::layout::text_width(value, size, bold, &format, self.theme);
        let drawn = measure(size)?;
        Ok(if self.hint.is_some() { drawn.max(measure(self.size(size))? / self.scale[0]) } else { drawn })
    }

    /// The width of a frame that keeps `value` on one line, also in a font that runs a little wider (`WIDER`).
    pub(super) fn width(&self, value: &str, size: f64, bold: bool) -> Result<f64> { self.width_with(value, size, bold, WIDER) }

    /// The width of a frame that keeps `value` on one line, with `air` as the factor on what it takes: `WIDER` or `EXACT`.
    pub(super) fn width_with(&self, value: &str, size: f64, bold: bool, air: f64) -> Result<f64> {
        Ok(if value.is_empty() { 0.0 } else { round(self.extent(value, size, bold)? * air + 2.0) })
    }

    /// The greatest `width` of `values`.
    pub(super) fn widest<'v>(&self, values: impl IntoIterator<Item = &'v str>, size: f64, bold: bool) -> Result<f64> {
        values.into_iter().try_fold(0.0_f64, |widest, value| Ok(widest.max(self.width(value, size, bold)?)))
    }

    /// How many lines, and how many full-width characters on each, a frame holds at `size`; `None` where it holds none.
    fn capacity(&self, room: &Room) -> Result<Option<(usize, usize)>> {
        let paragraphs = self.finished(&label("\u{3042}", room.size, "@dk1", room.bold));
        let probe = Element::Text { visual: None, id: "probe".into(), x: 0.0, y: 0.0, width: (room.width * self.scale[0]).max(0.01), height: (room.height * self.scale[1]).max(0.01), text: "\u{3042}".into(),
            font_size: self.size(room.size), color: "@dk1".into(), bold: room.bold, format: TextFormat { font_family: Some("@minor".into()), paragraphs, ..TextFormat::default() } };
        Ok(super::text_capacity(&probe, self.theme)?.map(|(lines, characters, _)| (lines, characters)))
    }

    /// Why `value` does not fit `room`, with what the room holds at the size the text ends up with; `None` where it fits. A preset asks
    /// before it draws, so that the message names the capacity and not only by how many pixels the text is too long.
    pub(super) fn check(&self, spec: &PartSpec, room: &Room, value: &str) -> Result<Option<PartOverflow>> {
        if value.is_empty() { return Ok(None); }
        let needed = self.height(&label(value, room.size, "@dk1", room.bold), room.width)?;
        // A word that is wider than the line is set beyond it, not broken, wherever the font has no place to break it.
        let latin = |word: &&str| word.chars().all(|character| character < '\u{2e80}');
        let word = value.split_whitespace().filter(latin).map(|word| self.extent(word, room.size, room.bold)).try_fold(0.0_f64, |widest, width| width.map(|width| widest.max(width * EXACT)))?;
        let tall = needed > room.height + 0.02;
        if !tall && word <= room.width { return Ok(None); }
        self.refusal(spec, room, value, if tall { needed } else { word }, tall).map(Some)
    }

    /// The refusal of a text that needs `needed` px of height and is not of one size, so that its caller has measured it.
    pub(super) fn too_tall(&self, spec: &PartSpec, room: &Room, value: &str, needed: f64) -> Result<PartOverflow> { self.refusal(spec, room, value, needed, true) }

    /// `needed` is a height where the text is too tall, otherwise the width of its longest word.
    fn refusal(&self, spec: &PartSpec, room: &Room, value: &str, needed: f64, tall: bool) -> Result<PartOverflow> {
        let holds = match self.capacity(room)? {
            // How many lines there are does not matter to a word that is longer than one.
            Some((_, characters)) if !tall => format!("a line of its place holds about {characters} full-width character{}", plural(characters)),
            Some((lines, characters)) => format!("its place holds {lines} line{} of about {characters} full-width character{}", plural(lines), plural(characters)),
            None => "its place holds no line of text".into(),
        };
        let excerpt: String = value.chars().take(40).map(|character| if character == '\n' { ' ' } else { character }).collect();
        let (measured, available) = if tall { (needed * self.scale[1], room.height * self.scale[1]) } else { (needed * self.scale[0], room.width * self.scale[0]) };
        Ok(PartOverflow {
            pointer: Some(room.pointer.clone()),
            message: format!("{} {} \"{excerpt}\" does not fit: at {}px {holds}; {} or, {LOWER}", spec.preset, room.what, pixels(self.size(room.size)), room.advice),
            missing_glyphs: false,
            measured: Some(measured.ceil() as u32),
            available: Some(available.floor().max(0.0) as u32),
        })
    }

    /// The refusal of a figure that does not hold all the entries of a list: how many it holds, at the first one without room.
    pub(super) fn too_many(&self, spec: &PartSpec, list: &str, what: &str, size: f64, counts: [usize; 2], heights: [f64; 2], advice: &str) -> PartOverflow {
        let [fits, all] = counts;
        PartOverflow {
            pointer: Some(format!("/data/{list}/{}", fits.min(all.saturating_sub(1)))),
            message: format!("{} {what}s do not fit: at {}px this frame holds {fits} of the {all} {what}{}; use at most {}, {advice}, enlarge the part frame or, {LOWER}", spec.preset, pixels(self.size(size)), plural(all), fits.max(1)),
            missing_glyphs: false,
            measured: Some((heights[0] * self.scale[1]).ceil() as u32),
            available: Some((heights[1] * self.scale[1]).floor().max(0.0) as u32),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The room of a text is measured with the indent that it ends up with: smaller with the text, as it was where the floor gives the text its size back, and
    /// larger in a part that gets larger.
    #[test]
    fn an_indent_is_measured_as_it_is_finished() {
        let theme = Theme::default();
        let bullets = super::super::briefing::Rich::default().bullet("Words", 16.0, "@dk1", 300).finish();
        for (scale, floor, size, indent) in [(0.8, 12.0, 12.8, 137_160), (0.8, 14.0, 14.0, 150_019), (0.8, 24.0, 24.0, 171_450), (1.5, 12.0, 24.0, 257_175), (1.5, 40.0, 40.0, 257_175)] {
            let hint = TextHint { floor, line_spacing: crate::rich_text::OPEN, paragraph_spacing: 0.0, horizontal: scale, vertical: scale };
            let finished = crate::parts::with_text_hint(Some(hint), || Fit::new(&theme).finished(&bullets));
            let found = finished[0].runs[0].style.font_size.unwrap();
            assert!((found - size).abs() < 1e-9, "{scale} {floor}: {found}");
            assert_eq!((finished[0].margin_left, finished[0].indent), (Some(indent), Some(-indent)), "{scale} {floor}");
        }
    }
}
