//! Two alternatives, each in a panel of its own. Their statements are pairs: both of a pair stand on one line, so that a reader can go across and
//! compare them. The second panel is set apart, as the second of two states is.
//!
//! The panels look like the cards of the design. What an author says about colors and about the size of the statements is kept: a text that does
//! not fit at a size that was asked for is refused by its name, not drawn smaller.
use super::{divide, even, gaps, ground, inset, measured, share, squeezed, Board, Line, Need, PartSurface, GROWTH, HEAD, PADDING, VEIL};
use crate::{
    composition_blocks::area,
    model::{Element, TextAlign, VerticalAlign},
    parts::{briefing::{icon, mix, shape, Fill}, marks::{border, disc}, ComparisonPanel, Drawing, PartData, PartOverflow, PartSpec, TextLocations},
    visual::VisualStyle,
    Error, Result,
};
use std::collections::BTreeMap;

/// The space between the panels where an arrow leads from the first to the second, beside and below each other, and the size of that arrow.
const PASSAGE: [f64; 2] = [64.0, 52.0];
const ARROW: [f64; 2] = [28.0, 48.0];
/// The narrowest panel beside another one, and the widest figure whose panels may stand below each other where they have more room there.
const PANEL: f64 = 220.0;
const STACKED: f64 = 760.0;
/// The space around a name on a color that the author gave it, across and down.
const TAG: [f64; 2] = [16.0, 8.0];
/// The disc behind an icon as a multiple of the text beside it, the part of the disc that the icon takes, and how much of the color of the panel
/// lies on the disc.
const DISC: f64 = 2.0;
const ICON: f64 = 0.58;
const TINT: f64 = 0.14;
/// A row may be this multiple of its text high, also where its words need less: few statements stand apart, not at the top of the slide.
const ROW: f64 = 3.6;

/// What both panels have in common. `sizes` are those of the name and of the statements of each; `names` is the height of the names, `head` that of
/// all above the first row, and `foot` what is left below the last one; `high` is the space above and below a statement.
struct Pair { beside: bool, width: f64, sizes: [[f64; 2]; 2], padding: [f64; 2], names: f64, head: f64, foot: f64, disc: f64, high: f64, rows: [Vec<f64>; 2] }

/// Whether an author chose the size of statements in this part.
pub(super) fn sized(spec: &PartSpec) -> bool { matches!(&spec.data, PartData::ComparisonPanels { panels, .. } if panels.iter().any(|panel| panel.body_size.is_some())) }

/// The statements of such a size, by the ID of their element.
pub(super) fn chosen(spec: &PartSpec, drawing: &Drawing) -> BTreeMap<String, f64> {
    let PartData::ComparisonPanels { panels, .. } = &spec.data else { return BTreeMap::new(); };
    drawing.elements.iter().filter_map(|element| {
        let Element::Text { id, font_size, .. } = element else { return None; };
        let place = drawing.pointer_of(id)?.strip_prefix("/data/panels/")?;
        let (panel, rest) = place.split_once('/')?;
        (rest != "label" && panels.get(panel.parse::<usize>().ok()?)?.body_size.is_some()).then(|| (id.clone(), *font_size))
    }).collect()
}

/// Those that got smaller than they were asked to be: the ones that take the most room, for the others would fit without them.
pub(super) fn reduced(chosen: &BTreeMap<String, f64>, elements: &[Element], locations: &TextLocations) -> Vec<PartOverflow> {
    let smaller: Vec<(f64, PartOverflow)> = elements.iter().filter_map(|element| {
        let Element::Text { id, font_size, height, .. } = element else { return None; };
        let size = chosen.get(id).filter(|size| font_size < size)?;
        let location = locations.get(id)?;
        Some((*height, crate::parts::fixed_size_overflow(*size, *font_size, &location.place, Some(&location.pointer))))
    }).collect();
    let tallest = smaller.iter().map(|(height, _)| *height).fold(0.0, f64::max);
    smaller.into_iter().filter(|(height, _)| *height >= tallest * 0.9).map(|(_, overflow)| overflow).collect()
}

impl Board<'_, '_> {
    fn plan_panels(&self, panels: &[ComparisonPanel], gap: [f64; 2], frame: [f64; 4], beside: bool, [name, detail]: [f64; 2]) -> Result<(Pair, Need)> {
        let (fit, crowned) = (&self.fit, self.look.surface == PartSurface::Header);
        let bare = self.look.surface == PartSurface::Open && panels.iter().all(|panel| panel.fill.is_none());
        let tag = if !crowned && panels.iter().any(|panel| panel.heading_fill.is_some()) { self.tag() } else { [0.0; 2] };
        let width = if beside { (frame[2] - gap[0]) / 2.0 } else { frame[2] };
        let sizes = [0, 1].map(|index: usize| { let body = panels[index].body_size.unwrap_or(detail); [name.max(body), body] });
        let body = sizes[0][1].min(sizes[1][1]);
        let padding = if bare { [0.0; 2] } else { fit.padding(PADDING.min(body * 1.1)) };
        let inner = width - 2.0 * padding[0];
        let disc = fit.marker(fit.size(sizes[0][1].max(sizes[1][1])) * DISC);
        let high = fit.tall((body * 0.42).max(6.0));
        let (mut broken, mut names, mut rows) = (0, 0.0_f64, [Vec::new(), Vec::new()]);
        for (index, panel) in panels.iter().enumerate() {
            let [name, body] = sizes[index];
            let (height, poor) = measured(fit, &Line::name(&panel.label, name, String::new()), inner - 2.0 * tag[0])?;
            (names, broken) = (names.max(height), broken + poor);
            for item in &panel.items {
                let line = Line { bold: false, ..Line::name(&item.text, body, String::new()) };
                let (height, poor) = measured(fit, &line, inner - self.lead(panel, disc))?;
                broken += poor;
                rows[index].push(height.max(if item.icon.is_some() { disc } else { 0.0 }) + 2.0 * high);
            }
        }
        if beside {
            let pairs: Vec<f64> = rows[0].iter().zip(&rows[1]).map(|(one, other): (&f64, &f64)| one.max(*other)).collect();
            rows = [pairs.clone(), pairs];
        }
        let head = if crowned { names + 2.0 * fit.padding(HEAD)[1] } else { padding[1] + names + 2.0 * tag[1] + fit.tall(body * 0.3) };
        let foot = padding[1] * 0.5;
        let (height, fixed) = if beside { (rows[0].iter().sum(), head + foot) } else { (rows.iter().flatten().sum(), 2.0 * (head + foot) + gap[1]) };
        let need = Need { height, available: frame[3] - fixed, broken, size: body, refusals: Vec::new() };
        Ok((Pair { beside, width, sizes, padding, names, head, foot, disc, high, rows }, need))
    }

    /// The space around a name on a color of its own, which has the corners of the design: the words begin where they end.
    fn tag(&self) -> [f64; 2] { [self.fit.wide(TAG[0].max(self.look.radius)), self.fit.tall(TAG[1])] }

    /// What the icons of a panel take from the width of its statements, all of which begin on one line.
    fn lead(&self, panel: &ComparisonPanel, disc: f64) -> f64 { if panel.items.iter().any(|item| item.icon.is_some()) { disc + self.fit.wide(14.0) } else { 0.0 } }

    pub(super) fn panels(&mut self, panels: &[ComparisonPanel], transition: bool, frame: [f64; 4]) -> Result<()> {
        let gap = if transition { [self.fit.wide(PASSAGE[0]), self.fit.tall(PASSAGE[1])] } else { gaps(&self.fit, self.look, 2) };
        let options: &[bool] = if frame[2] - gap[0] < 2.0 * self.fit.wide(PANEL) { &[false] } else if frame[2] <= self.fit.wide(STACKED) { &[true, false] } else { &[true] };
        let Some((_, (pair, need))) = self.best(options, |beside, sizes| self.plan_panels(panels, gap, frame, *beside, sizes))? else { return Err(Error::Invalid("two panels need a text size".into())); };
        let squeeze = squeezed(&need);
        let needs: Vec<f64> = pair.rows.iter().take(if pair.beside { 1 } else { 2 }).flatten().map(|need| need * squeeze).collect();
        let needs = even(&needs, need.available);
        let least = self.fit.tall(pair.sizes[0][1].min(pair.sizes[1][1]) * ROW);
        let limits: Vec<f64> = needs.iter().map(|need| (need * GROWTH).max(least)).collect();
        let mut first = share(&needs, &limits, need.available);
        let second = if pair.beside { first.clone() } else { first.split_off(panels[0].items.len()) };
        let rows = [first, second];
        let tall = [0, 1].map(|index: usize| pair.head + rows[index].iter().sum::<f64>() + pair.foot);
        let total = if pair.beside { tall[0] } else { tall[0] + gap[1] + tall[1] };
        let [left, top] = [frame[0], frame[1] + self.lift(frame[3] - total)];
        let places = [[left, top], if pair.beside { [left + pair.width + gap[0], top] } else { [left, top + tall[0] + gap[1]] }];
        for (index, panel) in panels.iter().enumerate() {
            let [x, y] = places[index];
            let tone = panel.accent.as_deref().unwrap_or(["@dk2", "@accent1"][index]);
            let ground = self.side([x, y, pair.width, tall[index]], panel.fill.as_deref(), (index == 1).then_some(tone));
            self.name(panel, index, &pair, [x, y], tone, &ground)?;
            let (inner, width) = (x + pair.padding[0], pair.width - 2.0 * pair.padding[0]);
            let lead = self.lead(panel, pair.disc);
            let mut line = y + pair.head;
            for (row, (item, height)) in panel.items.iter().zip(&rows[index]).enumerate() {
                if row > 0 { divide(self.drawing, [inner, line, width, 1.0]); }
                if let Some(value) = &item.icon {
                    let (center, side) = ([inner + pair.disc / 2.0, line + height / 2.0], pair.disc * squeeze);
                    let fill = panel.icon_fill.as_deref().unwrap_or(tone);
                    disc(self.drawing, center, side, fill, fill, 0.0);
                    if panel.icon_fill.is_none() { if let Some(Element::Shape { visual, .. }) = self.drawing.elements.last_mut() { *visual = Some(VisualStyle { opacity: Some(TINT), ..Default::default() }); } }
                    icon(self.drawing, value, center, side * ICON)?;
                }
                let words = Line { bold: false, ..Line::name(&item.text, pair.sizes[index][1], format!("panels[{index}].items[{row}].text")) };
                self.words(&words, inset([inner + lead, line, width - lead, *height], pair.high * squeeze), &ground, TextAlign::Left)?;
                line += height;
            }
            if index == 0 { self.passage([x, y, pair.width, tall[0]], gap, pair.beside, transition.then(|| panels[1].accent.as_deref().unwrap_or("@accent1"))); }
        }
        Ok(())
    }

    /// The area of a panel: that of a card of the design, in `tone` where it is set apart, or the color that the author gave it. Answers with what
    /// the words in it stand on.
    fn side(&mut self, frame: [f64; 4], own: Option<&str>, tone: Option<&str>) -> String {
        let quiet = border(self.fit.theme());
        let (fill, line, seen) = match (own, self.look.surface, tone) {
            (Some(own), ..) => ((own, None), None, own.to_owned()),
            (None, PartSurface::Open, _) => return ground(self.look).to_owned(),
            (None, PartSurface::Outline, tone) => (("@lt1", None), Some(tone.unwrap_or(&quiet)), "@lt1".to_owned()),
            (None, PartSurface::Tint, Some(tone)) => ((tone, Some(VEIL)), None, mix(tone, self.fit.theme(), 1.0 - VEIL)),
            _ => (("@lt2", None), None, "@lt2".to_owned()),
        };
        let element = area(self.drawing.id(), frame, fill, self.look.radius, line, 16.0);
        self.drawing.elements.push(element);
        seen
    }

    /// The name of a panel: on the head of a card where the design has one, otherwise in the color of the panel, or on the color that the author
    /// gave it.
    fn name(&mut self, panel: &ComparisonPanel, index: usize, pair: &Pair, [x, y]: [f64; 2], tone: &str, ground: &str) -> Result<()> {
        let line = Line::name(&panel.label, pair.sizes[index][0], format!("panels[{index}].label"));
        let (inner, width) = (x + pair.padding[0], pair.width - 2.0 * pair.padding[0]);
        let (ink, ground, frame, alignment, vertical) = if self.look.surface == PartSurface::Header {
            let fill = panel.heading_fill.as_deref().unwrap_or(tone);
            shape(self.drawing, Fill { preset: "rect", fill, stroke: fill, stroke_width: 0.0, radius: None }, [x, y, pair.width, pair.head], None);
            ("@lt1", fill, [inner, y, width, pair.head], TextAlign::Left, VerticalAlign::Middle)
        } else if let Some(fill) = &panel.heading_fill {
            let [across, down] = self.tag();
            let frame = [inner, y + pair.padding[1], (self.fit.width(&panel.label, line.size, true)? + 2.0 * across).min(width), pair.names + 2.0 * down];
            let element = area(self.drawing.id(), frame, (fill, None), self.look.radius, None, 16.0);
            self.drawing.elements.push(element);
            ("@lt1", fill.as_str(), [inner + across, frame[1] + down, frame[2] - 2.0 * across, pair.names], TextAlign::Center, VerticalAlign::Middle)
        } else {
            (tone, ground, [inner, y + pair.padding[1], width, pair.names], TextAlign::Left, VerticalAlign::Top)
        };
        let ink = panel.heading_color.clone().unwrap_or_else(|| self.drawing.readable_color(ink, ground, self.fit.size(line.size), true));
        self.put(&line, &ink, frame, alignment, vertical)
    }

    /// What stands between the two panels: an arrow in the color of the second one, or a thin line where nothing else keeps them apart.
    fn passage(&mut self, [x, y, width, height]: [f64; 4], gap: [f64; 2], beside: bool, arrow: Option<&str>) {
        let middle = if beside { [x + width + gap[0] / 2.0, y + height / 2.0] } else { [x + width / 2.0, y + height + gap[1] / 2.0] };
        let Some(fill) = arrow else {
            if self.look.surface == PartSurface::Open { divide(self.drawing, if beside { [middle[0], y, 1.0, height] } else { [x, middle[1], width, 1.0] }); }
            return;
        };
        let [long, wide] = ARROW.map(|side| self.fit.marker(side));
        let (preset, [across, down]) = if beside { ("chevron", [long, wide]) } else { ("downArrow", [wide, long]) };
        shape(self.drawing, Fill { preset, fill, stroke: fill, stroke_width: 0.0, radius: None }, [middle[0] - across / 2.0, middle[1] - down / 2.0, across, down], None);
    }
}
