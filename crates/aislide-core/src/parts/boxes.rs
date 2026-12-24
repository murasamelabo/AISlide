//! The diagrams whose entries stand in boxes: lists, groups, layers, the steps of a cycle, before and after, the terms of a formula, two panels
//! of paired statements, and the cells of a table.
//!
//! A box looks like the cards of the design (`PartLook`): a pale area, a thin frame that is alike on all sides, white space with thin lines
//! between neighbors, or a name on the accent color above or beside a pale area. None has a line along one of its edges. A drawing fills the
//! frame of the part itself, takes the largest text that fits it, and makes a box about as high as its words need. Texts that belong together
//! in neighboring boxes begin on one line. The table looks like the tables of content slides (`composition_table`), in every design.
//!
//! A part that an earlier version drew keeps the drawing in `diagrams`.
use super::{briefing::{heading, label, mix, shape, Fill}, count, display, finite, fit::{even, largest, share, Fit, Need}, look::{current, PartLook, PartSurface}, marks::{border, disc}, Drawing, PartData, PartFailure, PartItem, PartSpec, TextLocations};
use crate::{composition_blocks::{area, hairline}, composition_table, design::Theme, table_format::{CellPadding, TableFormat}, model::{validate_elements, Element, TextAlign, VerticalAlign}, Error, Result};
use std::{cell::Cell, collections::BTreeSet, f64::consts::PI};

mod panels;

/// The size of a name and that of what explains it, from the largest. The smallest ones are for frames that are really full.
const SIZES: [[f64; 2]; 11] = [[32.0, 24.0], [28.0, 22.0], [26.0, 20.0], [24.0, 18.0], [22.0, 17.0], [21.0, 16.0], [20.0, 16.0], [18.0, 15.0], [16.0, 14.0], [15.0, 13.0], [14.0, 12.0]];
/// Where the part has a title of its own, names stay smaller than that: the first sizes are left out.
const TITLED: usize = 2;
/// The size of the text around the part where nobody says it, and how much larger than that a name may be.
const USUAL: f64 = 20.0;
const NAMES: f64 = 1.35;
/// The padding of a box, and that of a name on the accent color above and below its words.
const PADDING: f64 = 20.0;
const HEAD: f64 = 8.0;
/// How much of the accent color lies on what is set apart: the message below a figure, and the second of two states.
const VEIL: f64 = 0.15;
/// A box grows with its frame, up to this multiple of what its words need. A box that is half empty looks as if something were missing.
const GROWTH: f64 = 1.5;
/// The part of the free height that stands above a figure without a title of its own.
const ABOVE: f64 = 0.4;
/// Text of this size reads with ease beside any other. Where the usual arrangement of a figure has less, another one may have more.
const EASY: f64 = 16.0;
/// The narrowest column of the usual arrangement of a figure, and of one that is tried because the frame is low or narrow.
const COLUMN: f64 = 132.0;
const NARROW: f64 = 84.0;
/// The canvas on which earlier versions drew every part, for a frame of any size.
const CANVAS: [f64; 2] = [1152.0, 512.0];

/// Category and variant of a preset that this module draws.
fn preset(spec: &PartSpec) -> Option<(&str, usize)> {
    let (category, variant) = spec.preset.split_once('/')?;
    let variant = ["balanced", "focus", "labeled", "panels"].iter().position(|known| *known == variant)?;
    let drawn = match category {
        "before-after" | "cycle" | "set" | "list-set" | "list-horizontal" | "list-enumeration" => true,
        "cross" => variant != 2,
        "layer" => variant != 1,
        "list" => variant != 0,
        "matrix" => variant == 2,
        "contrast" => variant >= 2,
        _ => false,
    };
    drawn.then_some((category, variant))
}

/// Whether the boxes of this part look like the cards of the design: the diagrams of this module, and the presets that are cards themselves.
pub(super) fn draws(spec: &PartSpec) -> bool { preset(spec).is_some() || matches!(spec.data, PartData::KpiCards { .. } | PartData::IconCards { .. }) }

/// Whether the part has boxes that choose the size of their text from the room they have, in every look but that of earlier versions.
pub(crate) fn sizes_itself(spec: &PartSpec) -> bool { preset(spec).is_some() }

thread_local! { static TEXT: Cell<Option<f64>> = const { Cell::new(None) }; }

struct RestoreText(Option<f64>);
impl Drop for RestoreText { fn drop(&mut self) { TEXT.with(|text| text.set(self.0)); } }

/// Runs `render` for a part on a slide whose text is `size` px large. What the boxes of the part say is not larger than that.
pub(crate) fn beside_text<T>(size: Option<f64>, render: impl FnOnce() -> T) -> T {
    let _restore = RestoreText(TEXT.with(|current| current.replace(size)));
    render()
}

/// Whether this module draws the part in the look that is announced (`look::with_look`).
pub(crate) fn native(spec: &PartSpec) -> bool { preset(spec).is_some() && current().surface != PartSurface::EdgeLine }

/// The frame of a part, and whether its title stands in it.
fn framed(spec: &PartSpec) -> ([f64; 4], bool) {
    spec.layout.as_ref().map_or(([64.0, 144.0, CANVAS[0], CANVAS[1]], true), |layout| ([layout.x, layout.y, layout.width, layout.height], layout.show_title))
}

/// How large a pixel of the drawing is on a page that is larger than usual: all of the part is larger there, as the text around it is.
fn unit([_, _, width, height]: [f64; 4], text: Option<f64>) -> f64 {
    text.map_or((width / CANVAS[0]).min(height / CANVAS[1]) / 1.2, |text| if text > 28.0 { text / 24.0 } else { 1.0 }).min(width / 160.0).min(height / 160.0).max(1.0)
}

/// A part of cards on such a page, for a frame of the usual size, which is then as large as its own (`placed`). On a composed slide its text
/// grows with that of the slide (`enlarge`). The corners of its boxes are as round as those of the cards on the page.
pub(super) fn on_large_page(spec: &PartSpec) -> Option<(PartSpec, PartLook)> {
    if preset(spec).is_some() || !draws(spec) || current().surface == PartSurface::EdgeLine || TEXT.with(Cell::get).is_some() || super::text_hint().is_some() { return None; }
    let unit = unit(framed(spec).0, None);
    let mut smaller = spec.clone();
    let layout = smaller.layout.as_mut().filter(|_| unit > 1.0)?;
    (layout.width, layout.height) = (layout.width / unit, layout.height / unit);
    Some((smaller, PartLook { radius: current().radius / unit, ..current() }))
}

/// A part that was drawn for a smaller frame, in the frame of `spec`.
pub(super) fn placed(mut part: Element, spec: &PartSpec) -> Element {
    let ([left, top, across, down], _) = framed(spec);
    if let Element::Group { x, y, width, height, .. } = &mut part { (*x, *y, *width, *height) = (left, top, across, down); }
    part
}

pub(super) fn create(id: &str, spec: &PartSpec, theme: &Theme) -> std::result::Result<(Element, TextLocations), PartFailure> {
    let (frame, titled) = framed(spec);
    let text = TEXT.with(Cell::get);
    let usual = unit(frame, text);
    // On a slide that somebody arranges by hand a part stays what it is in a small frame, as it always did: all of it becomes smaller, and the
    // preflight says that its text is small. A composed slide has no text below the smallest size, and a size that an author chose stays.
    let least = if text.is_some() || super::text_hint().is_some() || panels::sized(spec) { usual } else { (frame[2] / CANVAS[0]).min(frame[3] / CANVAS[1]).clamp(0.2, usual) };
    let mut unit = usual.min(frame[2] / 120.0).min(frame[3] / if titled { 152.0 } else { 64.0 }).max(least);
    let mut refused = None;
    loop {
        match drawn(id, spec, theme, unit) {
            Err(PartFailure::Overflow(texts)) if unit > least + 0.001 && !texts.iter().any(|text| text.missing_glyphs) => {
                refused.get_or_insert(PartFailure::Overflow(texts));
                unit = (unit * 0.85).max(least);
            }
            Err(failure) => return Err(refused.unwrap_or(failure)),
            drawn => return drawn,
        }
    }
}

/// The part in its frame, with `unit` pixels of the slide for each of the drawing.
fn drawn(id: &str, spec: &PartSpec, theme: &Theme, unit: f64) -> std::result::Result<(Element, TextLocations), PartFailure> {
    use sha2::{Digest, Sha256};
    let ([x, y, width, height], show_title) = framed(spec);
    let text = TEXT.with(Cell::get);
    let (view_width, view_height) = (width / unit, height / unit);
    let top = if show_title { 88.0 } else { 0.0 };
    if view_width < 120.0 || view_height - top < 64.0 { return Err(Error::Invalid(format!("{} requires a body region of at least 120x64px", spec.preset)).into()); }
    let mut drawing = Drawing::new(&format!("{id}-{}", &format!("{:x}", Sha256::digest(crate::canonical::bytes(spec)?))[..10])).with_theme(theme);
    if show_title { heading(&mut drawing, spec, view_width); }
    let fit = Fit::new(theme);
    let text = text.map_or_else(|| fit.size(USUAL), |text| text / unit);
    let look = PartLook { radius: current().radius / unit.max(1.0), ..current() };
    Board { fit, look, titled: show_title, text, drawing: &mut drawing }.draw(spec, [0.0, top, view_width, view_height - top])?;
    let locations = drawing.locations();
    let chosen = panels::chosen(spec, &drawing);
    if let Some(misfit) = crate::layout::fit_part_text(&mut drawing.elements, theme)? { return Err(super::misfit_failure(&spec.preset, &misfit, &locations)); }
    let reduced = panels::reduced(&chosen, &drawing.elements, &locations);
    if !reduced.is_empty() { return Err(PartFailure::Overflow(reduced)); }
    let result = Element::Group { visual: None, id: id.into(), x, y, width, height, view_width, view_height, children: drawing.elements };
    validate_elements(std::slice::from_ref(&result), (4096.0, 4096.0), 0, &mut BTreeSet::new(), &mut 0, &mut 0)?;
    let overflows = super::layout_overflows(&result, theme)?;
    if !overflows.is_empty() { return Err(PartFailure::Overflow(super::part_overflow_details(&spec.preset, overflows, &locations))); }
    Ok((result, locations))
}

/// One text of a box. `above` is its distance from the text above it, `place` where it is in the data of the part: `items[0].label`.
struct Line { text: String, size: f64, bold: bool, color: &'static str, dot: bool, above: f64, place: String }

impl Line {
    fn name(text: &str, size: f64, place: String) -> Self { Self { text: text.into(), size, bold: true, color: "@dk1", dot: false, above: 0.0, place } }
    fn detail(text: &str, size: f64, place: String) -> Self { Self { bold: false, color: "@dk2", above: (size * 0.35).round(), ..Self::name(text, size, place) } }
    /// An entry of a list, with a dot in front of it.
    fn entry(text: &str, size: f64, place: String) -> Self { Self { bold: false, dot: true, above: (size * 0.45).round(), ..Self::name(text, size, place) } }
    fn colored(self, color: &'static str) -> Self { Self { color, ..self } }
    fn below(self, above: f64) -> Self { Self { above, ..self } }
    fn in_color(&self, color: &'static str) -> Self { Self { text: self.text.clone(), place: self.place.clone(), color, ..*self } }
}

/// The name and the explanation of an entry.
fn entry(item: &PartItem, index: usize, [name, detail]: [f64; 2]) -> [Line; 2] {
    [Line::name(&item.label, name, format!("items[{index}].label")), Line::detail(&item.detail, detail, format!("items[{index}].detail"))]
}

/// Boxes side by side, in one row or in several. `strong` is the one that is set apart from the others, and `joined` says that a sign stands
/// between neighbors, where they have no line then.
#[derive(Clone, Copy)]
struct Grid { columns: usize, gap: [f64; 2], look: PartLook, strong: Option<usize>, joined: bool }

/// One row of a grid: the height of the name on the accent color, those of its lines with the space above them, and what all of it needs.
struct Tier { head: f64, lines: Vec<f64>, above: Vec<f64>, need: f64 }

struct Boxes { cells: Vec<Vec<Line>>, sizes: [f64; 2], width: f64, padding: [f64; 2], tiers: Vec<Tier>, tail: f64 }

/// Where the boxes of a grid came to stand, the sizes of their text and the end of the last row.
struct Placed { frames: Vec<[f64; 4]>, sizes: [f64; 2], bottom: f64 }

/// A row of a figure: what stands in front of its texts, the texts in columns, and what stands beside its box.
struct Row { front: Option<Line>, columns: Vec<Vec<Line>>, aside: Option<Line> }

/// How the rows of a figure are divided. `front` is the width of the cell in front of the texts, `None` for a number on a disc; `shares` are the
/// columns behind it as parts of the rest, and `aside` is the width of what stands beside the boxes.
struct Form { front: Option<f64>, shares: Vec<f64>, aside: f64, look: PartLook, strong: Option<usize> }

/// Where the ring of a cycle stands and how large it is, and whether what explains a step stands beside its name.
#[derive(Clone, Copy)]
struct Ring { beside: bool, side: f64, split: bool }

/// Left edge and width, inside a row.
type Span = [f64; 2];

struct Bands { rows: Vec<Row>, sizes: [f64; 2], disc: f64, cell: f64, front: Span, columns: Vec<Span>, aside: Span, high: f64, panel: f64, needs: Vec<f64> }

/// `text` is the size of the text around the part.
struct Board<'a, 'd> { fit: Fit<'a>, look: PartLook, titled: bool, text: f64, drawing: &'d mut Drawing }

impl<'a> Board<'a, '_> {
    fn draw(&mut self, spec: &PartSpec, area: [f64; 4]) -> Result<()> {
        let Some((category, variant)) = preset(spec) else { return Err(Error::Unsupported("unknown diagram recipe".into())); };
        if let PartData::ComparisonPanels { panels, transition } = &spec.data { return self.panels(panels, *transition, area); }
        if matches!(category, "set" | "list-set") { return self.groups(spec, category, variant, area); }
        if matches!(category, "matrix" | "contrast") { return self.table(&spec.data, area); }
        let PartData::Items { items, center } = &spec.data else { return Err(Error::Invalid("this diagram requires labeled items".into())); };
        match category {
            "before-after" => self.states(items, variant, area),
            "cross" => self.formula(items, center, variant, area),
            "cycle" => self.cycle(items, center, variant, area),
            "layer" => self.layers(items, variant, area),
            "list" if variant == 1 => self.numbered(items, area),
            _ => self.list(items, category, variant, area),
        }
    }

    // ---- What the figures say ----

    /// Entries side by side: boxes in the variant with labels, otherwise columns with thin lines between them, with a number above each name
    /// where the order counts.
    fn list(&mut self, items: &[PartItem], category: &str, variant: usize, area: [f64; 4]) -> Result<()> {
        if category == "list-horizontal" { count(items.len(), 2, 5)?; }
        let look = if variant == 2 { self.look } else { PartLook { surface: PartSurface::Open, radius: 0.0 } };
        let most = match category { "list-horizontal" => items.len(), "list-enumeration" if variant != 2 => 3, _ => 2 };
        let color = if self.look.surface == PartSurface::Open { "@accent1" } else { "@dk1" };
        self.boxes(area, &self.grids(items.len(), most, look, area), |_| Ok(0.0), |sizes| items.iter().enumerate().map(|(index, item)| {
            let [name, detail] = entry(item, index, sizes);
            if variant != 1 { return vec![name.colored(color), detail]; }
            vec![Line::name(&format!("{:02}", index + 1), (sizes[0] * 1.4).round(), format!("items[{index}]")).colored("@accent1"), name.below(2.0), detail]
        }).collect()).map(drop)
    }

    /// A list with numbers on discs, in every design with nothing but thin lines between its rows.
    fn numbered(&mut self, items: &[PartItem], area: [f64; 4]) -> Result<()> {
        let bare = items.iter().all(|item| item.detail.trim().is_empty());
        let beside = area[2] >= self.fit.wide(640.0);
        let form = Form { front: None, shares: if beside && !bare { vec![0.36, 0.64] } else { vec![1.0] }, aside: 0.0, look: PartLook { surface: PartSurface::Open, radius: 0.0 }, strong: None };
        self.rows(area, &form, |sizes| items.iter().enumerate().map(|(index, item)| {
            let [name, detail] = entry(item, index, sizes);
            Row { front: None, columns: if form.shares.len() > 1 { vec![vec![name], vec![detail]] } else { vec![vec![name, detail]] }, aside: None }
        }).collect()).map(drop)
    }

    fn states(&mut self, items: &[PartItem], variant: usize, area: [f64; 4]) -> Result<()> {
        count(items.len(), 2, 2)?;
        const WORDS: [&str; 2] = ["Before", "After"];
        let color = |index: usize| if index == 0 { "@dk2" } else { "@accent1" };
        // In a design with names on the accent color, only the state after the change has it.
        let strong = (variant > 0 || self.look.surface == PartSurface::Header).then_some(1);
        if variant == 2 && area[2] >= self.fit.wide(480.0) {
            let form = Form { front: Some((area[2] * 0.2).clamp(self.fit.wide(132.0), self.fit.wide(220.0))), shares: vec![1.0], aside: 0.0, look: self.look, strong };
            return self.rows(area, &form, |sizes| items.iter().enumerate().map(|(index, item)| {
                Row { front: Some(Line::name(WORDS[index], sizes[0], format!("items[{index}]")).colored(color(index))), columns: vec![entry(item, index, sizes).into()], aside: None }
            }).collect()).map(drop);
        }
        let arrow = variant == 1;
        let gap = if arrow { [self.fit.wide(96.0), self.fit.tall(64.0)] } else { gaps(&self.fit, self.look, 2) };
        let grid = |columns: usize| Grid { columns, gap, look: self.look, strong, joined: arrow };
        let grids = if area[2] - gap[0] >= 2.0 * self.fit.wide(180.0) { [2, 1] } else { [1, 2] }.map(grid);
        let placed = self.boxes(area, &grids, |_| Ok(0.0), |sizes| items.iter().enumerate().map(|(index, item)| {
            let [name, detail] = entry(item, index, sizes);
            vec![Line::name(WORDS[index], sizes[1], format!("items[{index}]")).colored(color(index)), name.below(4.0), detail]
        }).collect())?;
        if arrow {
            let [first, second] = [placed.frames[0], placed.frames[1]];
            let (long, wide) = (self.fit.marker(56.0), self.fit.marker(40.0));
            let beside = second[0] > first[0] + 1.0;
            let center = if beside { [(first[0] + first[2] + second[0]) / 2.0, first[1] + first[3] / 2.0] } else { [first[0] + first[2] / 2.0, (first[1] + first[3] + second[1]) / 2.0] };
            let (preset, [width, height]) = if beside { ("rightArrow", [long, wide]) } else { ("downArrow", [wide, long * 0.8]) };
            shape(self.drawing, Fill { preset, fill: "@accent1", stroke: "@accent1", stroke_width: 0.0, radius: None }, [center[0] - width / 2.0, center[1] - height / 2.0, width, height], None);
        }
        Ok(())
    }

    fn formula(&mut self, items: &[PartItem], center: &str, variant: usize, area: [f64; 4]) -> Result<()> {
        count(items.len(), 2, 4)?;
        let values: Vec<f64> = items.iter().filter_map(|item| item.value).collect();
        if !values.is_empty() && values.len() < items.len() { return Err(Error::Invalid("formula values must be supplied for every term or none".into())); }
        let result = if values.is_empty() { center.to_owned() } else {
            let value = if variant == 1 { values.iter().product() } else { values.iter().sum() };
            finite(value)?;
            format!("{center} = {}", display(value))
        };
        let gap = self.fit.wide(56.0);
        let columns = (area[2] - gap * (items.len() - 1) as f64) / items.len() as f64;
        let grid = |columns: usize| Grid { columns, gap: [gap, self.fit.tall(48.0)], look: self.look, strong: None, joined: true };
        let grids: Vec<Grid> = if columns >= self.fit.wide(COLUMN) { vec![grid(items.len()), grid(1)] } else if columns >= self.fit.wide(NARROW) { vec![grid(1), grid(items.len())] } else { vec![grid(1)] };
        let space = self.fit.tall(PADDING);
        // The result is a line of its own, a little larger than the names of its terms.
        let sum = |sizes: [f64; 2]| Line::name(&result, sizes[0].max(22.0), "center".into());
        let fit = self.fit;
        let band = |sizes: [f64; 2]| -> Result<f64> {
            let (height, _) = measured(&fit, &sum(sizes), area[2] - 2.0 * fit.padding(PADDING)[0])?;
            Ok(if height > 0.0 { height + 2.0 * fit.padding(12.0)[1] + space } else { 0.0 })
        };
        let placed = self.boxes(area, &grids, band, |sizes| items.iter().enumerate().map(|(index, item)| {
            let [name, detail] = entry(item, index, sizes);
            let value = Line::name(&item.value.map(display).unwrap_or_default(), (sizes[0] * 1.4).round(), format!("items[{index}].value")).colored("@accent1").below(2.0);
            vec![name, value, detail]
        }).collect())?;
        let sign = Line::name(if variant == 1 { "\u{d7}" } else { "+" }, 36.0, "items".into()).colored("@dk2");
        for pair in placed.frames.windows(2) {
            let ([x, y, width, height], next) = (pair[0], pair[1]);
            let frame = if next[0] > x + 1.0 { [x + width, y, next[0] - x - width, height] } else { [x, y + height, width, next[1] - y - height] };
            self.words(&sign, frame, "@lt1", TextAlign::Center)?;
        }
        let height = band(placed.sizes)? - space;
        if height > 0.0 { self.message(&sum(placed.sizes), [area[0], placed.bottom + space, area[2], height])?; }
        Ok(())
    }

    fn cycle(&mut self, items: &[PartItem], center: &str, variant: usize, area: [f64; 4]) -> Result<()> {
        count(items.len(), 2, 6)?;
        let [left, top, width, height] = area;
        // The ring is round on the finished slide, whatever the frame does with the drawing.
        let (across, down) = (width / self.fit.wide(1.0), self.fit.finished_height(height));
        let gap = if variant == 2 { 32.0 } else { 48.0 };
        let next = [left, top, width, height];
        let room = |ring: Ring| {
            let (wide, tall) = (self.fit.wide(ring.side), self.fit.tall(ring.side));
            let ([left, top, width, height], gap) = (next, self.fit.wide(if across < 560.0 { 20.0 } else { gap }));
            if ring.beside { [left + wide + gap, top, width - wide - gap, height] } else { [left, top + tall + self.fit.tall(16.0), width, height - tall - self.fit.tall(16.0)] }
        };
        // The steps stand beside the ring, or below it in a narrow frame. Where they have little room there, the ring gives way to them, or what
        // explains a step stands beside its name.
        let bare = items.iter().all(|item| item.detail.trim().is_empty());
        let (large, small) = (down.min(across * 0.38).min(420.0), (down * 0.42).min(across).min(320.0));
        let next_to = [(true, large), (true, large * 0.75)];
        let above = [(false, small), (false, small * 0.8), (false, small * 0.62)];
        let places: Vec<(bool, f64)> = if across >= 560.0 { next_to.into_iter().chain(above).collect() } else { above.into_iter().chain(next_to).collect() };
        let rings: Vec<Ring> = places.into_iter().flat_map(|(beside, side)| [false, true].map(|split| Ring { beside, side, split }))
            .filter(|ring| { let [_, _, width, height] = room(*ring); width >= self.fit.wide(if ring.split { 420.0 } else { 120.0 }) && height >= self.fit.tall(48.0) && !(ring.split && bare) && ring.side >= 72.0 }).collect();
        let form = |split: bool| Form { front: None, shares: if split { vec![0.36, 0.64] } else { vec![1.0] }, aside: 0.0, look: self.look, strong: None };
        let steps = |split: bool, sizes: [f64; 2]| -> Vec<Row> {
            items.iter().enumerate().map(|(index, item)| { let [name, detail] = entry(item, index, sizes); Row { front: None, columns: if split { vec![vec![name], vec![detail]] } else { vec![vec![name, detail]] }, aside: None } }).collect()
        };
        let Some(ring) = self.best(&rings, |ring, sizes| {
            let (bands, mut need) = self.plan_rows(room(*ring), &form(ring.split), sizes, steps(ring.split, sizes))?;
            // A ring that is too small for its name is no better than rows without room.
            let ratio = self.ratio(variant == 1);
            if self.middle(ratio, self.circled(ratio, [self.fit.wide(ring.side) / 2.0, self.fit.tall(ring.side) / 2.0]).0, center)?.is_some_and(|(_, name)| !name.fits()) { need.available *= 0.5; }
            Ok((bands, need))
        })?.map(|(ring, _)| *ring) else { return Err(Error::Invalid("cycle requires a larger part frame".into())); };
        let (beside, room, form) = (ring.beside, room(ring), form(ring.split));
        let (wide, tall) = (self.fit.wide(ring.side), self.fit.tall(ring.side));
        let start = self.drawing.elements.len();
        let [first, last] = self.rows(room, &form, |sizes| steps(ring.split, sizes))?;
        let rows = self.drawing.elements.len() - start;
        // Ring and rows are one figure: the ring stands beside the middle of the rows.
        let middle = if beside { [left + wide / 2.0, ((first + last) / 2.0).clamp(top + tall / 2.0, (top + height - tall / 2.0).max(top + tall / 2.0))] } else { [left + width / 2.0, top + tall / 2.0] };
        self.ring(middle, [wide / 2.0, tall / 2.0], items.len(), variant == 1, center)?;
        // The ring has the name of the cycle, which is read before its steps.
        self.drawing.elements[start..].rotate_left(rows);
        Ok(())
    }

    /// The radius of the space inside a ring, as a part of that of the ring.
    fn ratio(&self, strong: bool) -> f64 { match (self.look.surface, strong) { (_, true) => 0.64, (PartSurface::Open, _) => 0.78, _ => 0.72 } }

    /// The radius that a ring can have in this space, the size of the numbers on its arrows, and half of the frame of a number. A frame is no wider than the
    /// arrow under it, for a number at the side of the ring would lead out of the part. Where it needs more than that, the ring gives way to it.
    fn circled(&self, ratio: f64, space: [f64; 2]) -> ([f64; 2], f64, [f64; 2]) {
        let size = (space[0] / self.fit.wide(1.0) * (1.0 - ratio) * 0.52).clamp(12.0, 24.0).round();
        let own = self.fit.size(size);
        let mut half = [self.fit.wide(own), self.fit.tall(own)];
        let mut share = 1.0_f64;
        for (half, space) in half.iter_mut().zip(space) {
            *half = half.min((space * (1.0 - ratio) * 0.499).max(*half * 0.8));
            // A number stands in the middle of its arrow.
            share = share.min((1.0 - *half * 1.001 / space) * 2.0 / (1.0 + ratio));
        }
        (space.map(|radius| radius * share), size, half)
    }

    /// The name of a cycle in the space inside its ring: its size, half of the frame it has, and what it needs of that.
    fn middle(&self, ratio: f64, radius: [f64; 2], name: &str) -> Result<Option<((f64, [f64; 2]), Need)>> {
        if name.trim().is_empty() { return Ok(None); }
        let [half, high] = [radius[0] * ratio * 0.80, radius[1] * ratio * 0.58];
        let sizes: Vec<f64> = [28.0, 26.0, 24.0, 22.0, 20.0, 18.0, 16.0, 14.0, 12.0].into_iter().filter(|size| *size <= (self.text * NAMES).max(12.0)).collect();
        let (size, need) = largest(&sizes, |size: f64| {
            let (height, broken) = measured(&self.fit, &Line::name(name, size, "center".into()), 2.0 * half)?;
            Ok((size, Need { height, available: 2.0 * high, broken, size, refusals: Vec::new() }))
        })?;
        Ok(Some(((size, [half, high]), need)))
    }

    /// Arrows that follow each other in a circle, each with the number of its step, around the name of the cycle.
    fn ring(&mut self, center: [f64; 2], space: [f64; 2], steps: usize, strong: bool, name: &str) -> Result<()> {
        let ratio = self.ratio(strong);
        let (radius, size, [half, high]) = self.circled(ratio, space);
        let step = 2.0 * PI / steps as f64;
        let ink = crate::preset_stages::ink(self.fit.theme());
        for index in 0..steps {
            let begin = -PI / 2.0 + index as f64 * step + 0.04;
            let (end, shoulder) = (begin + step - 0.1, begin + step - 0.26);
            let point = |angle: f64, share: f64| [center[0] + radius[0] * share * angle.cos(), center[1] + radius[1] * share * angle.sin()];
            let along = |sample: usize| begin + (shoulder - begin) * sample as f64 / 24.0;
            let mut points: Vec<_> = (0..=24).map(|sample| point(along(sample), 1.0)).collect();
            points.push(point(end, (1.0 + ratio) / 2.0));
            points.extend((0..=24).rev().map(|sample| point(along(sample), ratio)));
            self.drawing.polygon(points, "@accent1", "@accent1");
            let [x, y] = point((begin + shoulder) / 2.0, (1.0 + ratio) / 2.0);
            self.words(&Line::name(&(index + 1).to_string(), size, format!("items[{index}]")).colored(ink), [x - half, y - high, 2.0 * half, 2.0 * high], "@accent1", TextAlign::Center)?;
        }
        let Some(((size, [half, high]), _)) = self.middle(ratio, radius, name)? else { return Ok(()); };
        self.words(&Line::name(name, size, "center".into()), [center[0] - half, center[1] - high, 2.0 * half, 2.0 * high], "@lt1", TextAlign::Center)
    }

    fn layers(&mut self, items: &[PartItem], variant: usize, area: [f64; 4]) -> Result<()> {
        count(items.len(), 2, 6)?;
        let bare = items.iter().all(|item| item.detail.trim().is_empty());
        // Layers lie on each other, so they are areas in a design without boxes too.
        let look = if self.look.surface == PartSurface::Open { PartLook { surface: PartSurface::Tint, radius: 0.0 } } else { self.look };
        let aside = if variant == 2 && !bare { area[2] * 0.4 } else { 0.0 };
        let front = if bare || variant == 2 { area[2] - aside } else { (area[2] * 0.32).max(self.fit.wide(120.0)) };
        let form = Form { front: Some(front), shares: if bare || variant == 2 { Vec::new() } else { vec![1.0] }, aside, look, strong: None };
        let color = if self.look.surface == PartSurface::Open { "@accent1" } else { "@dk1" };
        self.rows(area, &form, |sizes| items.iter().enumerate().map(|(index, item)| {
            let [name, detail] = entry(item, index, sizes);
            let (columns, aside) = if form.shares.is_empty() { (Vec::new(), (!bare).then_some(detail)) } else { (vec![vec![detail]], None) };
            Row { front: Some(name.colored(color)), columns, aside }
        }).collect()).map(drop)
    }

    fn groups(&mut self, spec: &PartSpec, category: &str, variant: usize, area: [f64; 4]) -> Result<()> {
        let PartData::Groups { groups } = &spec.data else { return Err(Error::Invalid("group data required".into())); };
        count(groups.len(), 2, if category == "set" { 3 } else { 6 })?;
        let color = if self.look.surface == PartSurface::Open { "@accent1" } else { "@dk1" };
        let place = |group: usize, item: usize| format!("groups[{group}].items[{item}]");
        if variant == 1 && area[2] >= self.fit.wide(480.0) {
            let front = (area[2] * 0.22).clamp(self.fit.wide(132.0), self.fit.wide(260.0));
            let most = groups.iter().map(|group| group.items.len()).max().unwrap_or(1);
            let columns = self.columns(most, most, 120.0, self.look, area[2] - front);
            let form = Form { front: Some(front), shares: vec![1.0 / columns as f64; columns], aside: 0.0, look: self.look, strong: None };
            return self.rows(area, &form, |sizes| groups.iter().enumerate().map(|(index, group)| {
                let mut stacks: Vec<Vec<Line>> = (0..columns).map(|_| Vec::new()).collect();
                for (item, value) in group.items.iter().enumerate() { stacks[item % columns].push(Line::entry(value, sizes[1], place(index, item))); }
                Row { front: Some(Line::name(&group.label, sizes[0], format!("groups[{index}].label")).colored(color)), columns: stacks, aside: None }
            }).collect()).map(drop);
        }
        self.boxes(area, &self.grids(groups.len(), if variant == 2 { groups.len() } else { 3 }, self.look, area), |_| Ok(0.0), |sizes| groups.iter().enumerate().map(|(index, group)| {
            let mut lines = vec![Line::name(&group.label, sizes[0], format!("groups[{index}].label")).colored(color)];
            lines.extend(group.items.iter().enumerate().map(|(item, value)| Line::entry(value, sizes[1], place(index, item))));
            lines
        }).collect()).map(drop)
    }

    /// A native table: the names of its columns on the accent color, and rows that get higher with the frame, up to a point.
    fn table(&mut self, data: &PartData, area: [f64; 4]) -> Result<()> {
        let (id, rows) = super::diagrams::table(self.drawing, data)?;
        let (fit, numbers) = (self.fit, composition_table::numbers(&rows));
        let mut sizes: Vec<f64> = self.sizes().iter().map(|[_, detail]| *detail).collect();
        sizes.dedup();
        let ((size, side, high, columns, needs), need) = largest(&sizes, |size: f64| {
            let (side, high) = (fit.wide(14.0), fit.padding(14.0_f64.min(size * 0.7))[1]);
            let columns = composition_table::columns(&rows, None, area[2], [fit.wide(fit.size(size)), side], |value, bold| fit.width(value, size, bold))?;
            let (mut broken, mut needs) = (0, Vec::new());
            for (row, cells) in rows.iter().enumerate() {
                let mut tallest = 0.0_f64;
                for (column, value) in cells.iter().enumerate() {
                    let line = Line { bold: composition_table::strong(row, column, cells.len(), None), ..Line::name(value, size, String::new()) };
                    let (height, poor) = measured(&fit, &line, (columns[column] - 2.0 * side).max(1.0))?;
                    (tallest, broken) = (tallest.max(height), broken + poor);
                }
                needs.push(tallest + 2.0 * high);
            }
            let height = needs.iter().sum();
            Ok(((size, side, high, columns, needs), Need { height, available: area[3], broken, size, refusals: Vec::new() }))
        })?;
        let mut needs = composition_table::cut(&needs, need.available.max(need.height * 0.05));
        let head = needs.remove(0);
        let needs = even(&needs, need.available - head);
        let limits: Vec<f64> = needs.iter().map(|need| need * GROWTH).collect();
        let heights = [vec![head], share(&needs, &limits, need.available - head)].concat();
        let height = heights.iter().sum::<f64>();
        // Half of the space above and below a text is its own, so that a line that is a little taller in PowerPoint still has room.
        let around = heights.iter().fold(high / 2.0, |around, height| around.min(height / 4.0));
        let padding = CellPadding { left: side, right: side, top: around, bottom: around };
        let mut margins = Vec::with_capacity(rows.len() * columns.len());
        for (row, cells) in rows.iter().enumerate() {
            for (column, value) in cells.iter().enumerate() {
                let words = label(value, size, "@dk1", composition_table::strong(row, column, cells.len(), None));
                margins.push(if numbers[column] { 0.0 } else { fit.slack(&words, (columns[column] - 2.0 * side).max(1.0), false)? });
            }
        }
        let format = TableFormat { column_widths: Some(composition_table::pixels(columns)), row_heights: Some(composition_table::pixels(heights)), cells: composition_table::cells(&rows, &numbers, None, composition_table::head(fit.theme(), size, true), &padding, &margins), ..Default::default() };
        self.drawing.elements.push(Element::Table { id, x: area[0], y: area[1] + self.lift(area[3] - height), width: area[2], height, rows, font_size: size, format });
        Ok(())
    }

    // ---- Boxes in a grid ----

    /// As many columns for `entries` as leave each of them `least` px of the finished slide, at most `most`. Four in three columns would leave
    /// one alone.
    fn columns(&self, entries: usize, most: usize, least: f64, look: PartLook, width: f64) -> usize {
        let most = most.min(entries);
        let fits = |columns: &usize| (width - gaps(&self.fit, look, most)[0] * (*columns - 1) as f64) / *columns as f64 >= self.fit.wide(least);
        match (1..=most).rev().find(fits).unwrap_or(1) { 3 if entries == 4 => 2, columns => columns }
    }

    /// Grids for `entries` boxes that are alike: the usual one, with at most `most` columns, and those with more or fewer columns whose rows are
    /// full, for a frame in which the usual one has little room.
    fn grids(&self, entries: usize, most: usize, look: PartLook, area: [f64; 4]) -> Vec<Grid> {
        let usual = self.columns(entries, most, COLUMN, look, area[2]);
        let grid = |columns: usize| {
            let [across, down] = gaps(&self.fit, look, columns);
            Grid { columns, gap: [across, down.min(area[3] * 0.1).max(self.fit.tall(8.0))], look, strong: None, joined: false }
        };
        let others = (usual + 1..=entries).chain((1..usual).rev()).map(grid).filter(|grid| entries % grid.columns == 0 && (area[2] - grid.gap[0] * (grid.columns - 1) as f64) / grid.columns as f64 >= self.fit.wide(NARROW));
        std::iter::once(grid(usual)).chain(others).collect()
    }

    /// The first of `options` whose text is easy to read and whole, or else the one that comes nearest to that.
    fn best<'o, O, P>(&self, options: &'o [O], plan: impl Fn(&'o O, [f64; 2]) -> Result<(P, Need)>) -> Result<Option<(&'o O, (P, Need))>> {
        let enough = self.text.min(EASY);
        let mut best: Option<(f64, &O, (P, Need))> = None;
        for option in options {
            let (planned, need) = largest(self.sizes(), |sizes| plan(option, sizes))?;
            let rank = if !need.fits() { squeezed(&need) } else { need.size.min(enough) + if need.broken == 0 { 200.0 } else { 100.0 } };
            if best.as_ref().is_none_or(|(known, ..)| rank > known + 0.01) { best = Some((rank, option, (planned, need))); }
            if rank >= 200.0 + enough - 0.01 { break; }
        }
        Ok(best.map(|(_, option, planned)| (option, planned)))
    }

    fn plan(&self, area: [f64; 4], grid: &Grid, sizes: [f64; 2], cells: Vec<Vec<Line>>, tail: f64) -> Result<(Boxes, Need)> {
        let width = (area[2] - grid.gap[0] * (grid.columns - 1) as f64) / grid.columns as f64;
        let header = grid.look.surface == PartSurface::Header;
        // Small text needs less space around it.
        let padding = if grid.look.surface == PartSurface::Open { [0.0; 2] } else { self.fit.padding(PADDING.min(sizes[1] * 1.1)) };
        let (mut broken, mut least, mut tiers) = (0, sizes[0], Vec::new());
        for row in cells.chunks(grid.columns) {
            let mut lines = vec![0.0_f64; row.iter().map(Vec::len).max().unwrap_or(0)];
            let mut above = vec![0.0_f64; lines.len()];
            for cell in row { for (index, line) in cell.iter().enumerate() {
                let (height, poor) = measured(&self.fit, line, width - 2.0 * padding[0])?;
                broken += poor;
                lines[index] = lines[index].max(height);
                if height > 0.0 { above[index] = above[index].max(self.fit.tall(line.above)); least = least.min(line.size); }
            } }
            let first = (usize::from(header)..lines.len()).find(|index| lines[*index] > 0.0);
            // The first text of a box, or below its name, has the padding above it.
            if let Some(first) = first { above[first] = 0.0; }
            let body: f64 = lines.iter().zip(&above).skip(usize::from(header)).map(|(line, above)| line + above).sum();
            let name = lines.first().copied().unwrap_or(0.0) + 2.0 * self.fit.padding(HEAD)[1];
            tiers.push(match (header, first) {
                (true, None) => { let need = name.max(lines[0] + 2.0 * padding[1]); Tier { head: need, lines, above, need } }
                (true, Some(_)) => Tier { head: name, need: name + body + 1.6 * padding[1], lines, above },
                _ => Tier { head: 0.0, need: body + 2.0 * padding[1], lines, above },
            });
        }
        let available = area[3] - grid.gap[1] * (tiers.len() - 1) as f64 - tail;
        let need = Need { height: tiers.iter().map(|tier| tier.need).sum(), available, broken, size: least, refusals: Vec::new() };
        Ok((Boxes { cells, sizes, width, padding, tiers, tail }, need))
    }

    /// Draws `cells`, each a list of texts, as boxes in the best of `grids`. `tail` is the height that the figure needs below them.
    fn boxes(&mut self, area: [f64; 4], grids: &[Grid], tail: impl Fn([f64; 2]) -> Result<f64>, cells: impl Fn([f64; 2]) -> Vec<Vec<Line>>) -> Result<Placed> {
        let Some((grid, (boxes, need))) = self.best(grids, |grid, sizes| self.plan(area, grid, sizes, cells(sizes), tail(sizes)?))? else { return Err(Error::Invalid("a figure needs a grid".into())); };
        let (surface, open) = (grid.look.surface, grid.look.surface == PartSurface::Open);
        // Where even the smallest text is too much, its frames share what there is, and the text of each is fitted or refused by its name.
        let squeeze = squeezed(&need);
        let needs: Vec<f64> = boxes.tiers.iter().map(|tier| tier.need * squeeze).collect();
        let limits: Vec<f64> = needs.iter().map(|need| need * if open { 1.0 } else { GROWTH }).collect();
        let heights = share(&needs, &limits, need.available);
        let gaps = grid.gap[1] * (heights.len() - 1) as f64;
        let mut y = area[1] + self.lift(area[3] - heights.iter().sum::<f64>() - gaps - boxes.tail);
        let ground = ground(grid.look);
        let ink = crate::preset_stages::ink(self.fit.theme());
        let mut frames = Vec::new();
        for (row, (cells, tier)) in boxes.cells.chunks(grid.columns).zip(&boxes.tiers).enumerate() {
            let height = heights[row];
            let lines: Vec<f64> = tier.lines.iter().map(|line| line * squeeze).collect();
            let head = if tier.head >= tier.need - 0.01 && tier.head > 0.0 { height } else { tier.head * squeeze };
            let texts = lines.iter().filter(|line| **line > 0.0).count();
            // A taller box spreads its list a little, and the rest stands above and below the words.
            let dots = cells.iter().map(|cell| cell.iter().filter(|line| line.dot).count()).max().unwrap_or(0);
            let free = height - tier.need * squeeze;
            let spread = if dots > 1 { (free * 0.6 / dots as f64).min(self.fit.tall(boxes.sizes[1] * 0.5)) } else { 0.0 };
            let rest = free - spread * dots.saturating_sub(1) as f64;
            for (column, cell) in cells.iter().enumerate() {
                let index = row * grid.columns + column;
                let strong = grid.strong == Some(index);
                let x = area[0] + column as f64 * (boxes.width + grid.gap[0]);
                let frame = [x, y, boxes.width, height];
                frames.push(frame);
                panel(self.drawing, frame, grid.look, strong, self.fit.theme());
                let (inner, width) = (x + boxes.padding[0], boxes.width - 2.0 * boxes.padding[0]);
                let ground = if strong && surface == PartSurface::Tint { mix("@accent1", self.fit.theme(), 1.0 - VEIL) } else { ground.to_owned() };
                let mut top = y + head + rest / 2.0 + boxes.padding[1] * squeeze * if head > 0.0 { 0.8 } else { 1.0 };
                for (index, line) in cell.iter().enumerate() {
                    if index == 0 && head > 0.0 {
                        let fill = if grid.strong.is_some() && !strong { "@dk2" } else { "@accent1" };
                        shape(self.drawing, Fill { preset: "rect", fill, stroke: fill, stroke_width: 0.0, radius: None }, [x, y, boxes.width, head], None);
                        self.words(&line.in_color(if fill == "@accent1" { ink } else { "@lt1" }), [inner, y, width, head], fill, if texts == 1 { TextAlign::Center } else { TextAlign::Left })?;
                        continue;
                    }
                    if lines[index] <= 0.0 { continue; }
                    top += tier.above[index] * squeeze + if line.dot && index > 1 { spread } else { 0.0 };
                    if texts == 1 && !open { self.words(line, inset([inner, y, width, height], boxes.padding[1] * squeeze), &ground, TextAlign::Center)?; }
                    else { self.line(line, [inner, top, width, lines[index]], &ground)?; }
                    top += lines[index];
                }
                if open && column > 0 && !grid.joined { divide(self.drawing, [x - grid.gap[0] / 2.0, y - self.fit.tall(4.0), 1.0, height + self.fit.tall(8.0)]); }
            }
            y += height + grid.gap[1];
        }
        Ok(Placed { frames, sizes: boxes.sizes, bottom: y - grid.gap[1] })
    }

    // ---- Rows ----

    fn plan_rows(&self, area: [f64; 4], form: &Form, sizes: [f64; 2], rows: Vec<Row>) -> Result<(Bands, Need)> {
        let surface = form.look.surface;
        let panel = area[2] - form.aside;
        let [side, high] = self.fit.padding(14.0_f64.min(sizes[1] * 0.75));
        let side = if surface == PartSurface::Open { 0.0 } else { side.max(self.fit.wide(PADDING)) };
        let number = numeral(sizes);
        let disc = self.fit.marker(self.fit.size(number) * 2.0);
        // The cell on the accent color, in a design that has one; words and numbers in front of a row stand in the same place without it.
        let (cell, front, start) = match (form.front, surface) {
            (Some(width), PartSurface::Header) => (width, [self.fit.wide(16.0), width - self.fit.wide(32.0)], width + side),
            (None, PartSurface::Header) => { let width = disc + self.fit.wide(16.0); (width, [0.0, width], width + side) }
            (Some(width), _) => (0.0, [side, width - side - self.fit.wide(16.0)], width),
            (None, _) => (0.0, [if surface == PartSurface::Open { 0.0 } else { self.fit.wide(16.0) }, disc], if surface == PartSurface::Open { disc + self.fit.wide(20.0) } else { disc + self.fit.wide(32.0) }),
        };
        let (between, room) = (self.fit.wide(24.0), panel - start - side);
        let mut x = start;
        let columns: Vec<Span> = form.shares.iter().map(|share| { let span = [x, room * share - if form.shares.len() > 1 { between } else { 0.0 }]; x += room * share; span }).collect();
        let aside = [panel + self.fit.wide(24.0), form.aside - self.fit.wide(24.0)];
        let (mut broken, mut least, mut needs) = (0, sizes[0], Vec::new());
        let mut asked = |line: &Line, width: f64| -> Result<f64> {
            let (height, poor) = measured(&self.fit, line, width)?;
            broken += poor;
            if height > 0.0 { least = least.min(line.size); }
            Ok(height)
        };
        for row in &rows {
            let mut tallest = if form.front.is_none() { disc } else { 0.0 };
            if let Some(line) = &row.front { tallest = tallest.max(asked(line, front[1])?); }
            if let Some(line) = &row.aside { tallest = tallest.max(asked(line, aside[1])?); }
            for (stack, [_, width]) in row.columns.iter().zip(&columns) {
                let mut total = 0.0;
                for line in stack { let height = asked(line, *width)?; if height > 0.0 { total += height + if total > 0.0 { self.fit.tall(line.above) } else { 0.0 }; } }
                tallest = tallest.max(total);
            }
            needs.push(tallest + 2.0 * high);
        }
        let available = area[3] - self.between(form.look, rows.len(), area[3]) * (rows.len() - 1) as f64;
        let need = Need { height: needs.iter().sum(), available, broken, size: least, refusals: Vec::new() };
        Ok((Bands { rows, sizes, disc, cell, front, columns, aside, high, panel, needs }, need))
    }

    /// The space between the rows of a figure that is `height` px high; where they have no boxes, a thin line stands on their edge.
    fn between(&self, look: PartLook, rows: usize, height: f64) -> f64 {
        if look.surface == PartSurface::Open { return 0.0; }
        self.fit.tall(if rows > 5 { 8.0 } else { 12.0 }).min(height / rows as f64 * 0.16).max(self.fit.tall(4.0))
    }

    /// Draws `rows` below each other, and answers where they begin and end.
    fn rows(&mut self, area: [f64; 4], form: &Form, rows: impl Fn([f64; 2]) -> Vec<Row>) -> Result<[f64; 2]> {
        let (bands, need) = largest(self.sizes(), |sizes| self.plan_rows(area, form, sizes, rows(sizes)))?;
        let surface = form.look.surface;
        let squeeze = squeezed(&need);
        let needs = even(&bands.needs.iter().map(|need| need * squeeze).collect::<Vec<_>>(), need.available);
        let limits: Vec<f64> = needs.iter().map(|need| need * GROWTH).collect();
        let heights = share(&needs, &limits, need.available);
        let gap = self.between(form.look, heights.len(), area[3]);
        let mut y = area[1] + self.lift(area[3] - heights.iter().sum::<f64>() - gap * (heights.len() - 1) as f64);
        let first = y;
        let ink = crate::preset_stages::ink(self.fit.theme());
        let plain = ground(form.look);
        for (index, (row, height)) in bands.rows.iter().zip(heights).enumerate() {
            let strong = form.strong == Some(index);
            let ground = if strong && surface == PartSurface::Tint { mix("@accent1", self.fit.theme(), 1.0 - VEIL) } else { plain.to_owned() };
            let x = area[0];
            if surface == PartSurface::Open { if index > 0 { divide(self.drawing, [x, y, bands.panel, 1.0]); } }
            else { panel(self.drawing, [x, y, bands.panel, height], form.look, strong, self.fit.theme()); }
            let fill = if form.strong.is_some() && !strong { "@dk2" } else { "@accent1" };
            if bands.cell > 0.0 { shape(self.drawing, Fill { preset: "rect", fill, stroke: fill, stroke_width: 0.0, radius: None }, [x, y, bands.cell, height], None); }
            let front = inset([x + bands.front[0], y, bands.front[1], height], bands.high * squeeze);
            match &row.front {
                Some(line) if bands.cell > 0.0 => self.words(&line.in_color(if fill == "@accent1" { ink } else { "@lt1" }), front, fill, TextAlign::Left)?,
                Some(line) => self.words(line, front, &ground, TextAlign::Left)?,
                None => {
                    let number = Line::name(&(index + 1).to_string(), numeral(bands.sizes), format!("items[{index}]")).colored(ink);
                    let side = bands.disc * squeeze;
                    let center = [front[0] + front[2] / 2.0, y + height / 2.0];
                    if bands.cell > 0.0 { self.words(&number, front, "@accent1", TextAlign::Center)?; }
                    else {
                        disc(self.drawing, center, side, "@accent1", "@accent1", 0.0);
                        self.words(&number, [center[0] - side / 2.0, center[1] - side / 2.0, side, side], "@accent1", TextAlign::Center)?;
                    }
                }
            }
            for (stack, [left, width]) in row.columns.iter().zip(&bands.columns) { self.stack(stack, [x + left, y, *width, height], bands.high * squeeze, &ground)?; }
            if let Some(line) = &row.aside { self.words(line, [x + bands.aside[0], y, bands.aside[1], height], "@lt1", TextAlign::Left)?; }
            y += height + gap;
        }
        Ok([first, y - gap])
    }

    /// Texts below each other in the middle of `frame`. A single one has all of its height but the padding.
    fn stack(&mut self, lines: &[Line], [x, y, width, height]: [f64; 4], padding: f64, ground: &str) -> Result<()> {
        let lines: Vec<&Line> = lines.iter().filter(|line| !line.text.trim().is_empty()).collect();
        if let [line] = lines[..] { if !line.dot { return self.words(line, inset([x, y, width, height], padding), ground, TextAlign::Left); } }
        let tall = lines.iter().map(|line| Ok(measured(&self.fit, line, width)?.0)).collect::<Result<Vec<f64>>>()?;
        let above: Vec<f64> = lines.iter().enumerate().map(|(index, line)| if index == 0 { 0.0 } else { self.fit.tall(line.above) }).collect();
        let needed = tall.iter().chain(&above).sum::<f64>();
        let squeeze = ((height - 2.0 * padding) / needed.max(1.0)).min(1.0);
        let mut top = y + (height - needed * squeeze) / 2.0;
        for ((line, tall), above) in lines.into_iter().zip(tall).zip(above) {
            top += above * squeeze;
            self.line(line, [x, top, width, tall * squeeze], ground)?;
            top += tall * squeeze;
        }
        Ok(())
    }

    // ---- Pieces ----

    /// The sizes that suit the text around the part.
    fn sizes(&self) -> &'static [[f64; 2]] {
        let suits = |[name, detail]: &[f64; 2]| *detail <= self.text + 0.01 && *name <= self.text * NAMES + 0.01;
        let first = SIZES.iter().position(suits).unwrap_or(SIZES.len() - 1);
        &SIZES[first.max(if self.titled { TITLED } else { 0 })..]
    }

    /// How far a figure stands below the top of its frame, of which `free` px stay empty.
    fn lift(&self, free: f64) -> f64 { if self.titled { 0.0 } else { free.max(0.0) * ABOVE } }

    /// A text of a box at the top of its frame, behind its dot where it has one.
    fn line(&mut self, line: &Line, [x, y, width, height]: [f64; 4], ground: &str) -> Result<()> {
        let indent = indent(&self.fit, line);
        if line.dot {
            let side = self.fit.marker((self.fit.size(line.size) * 0.36).max(6.0));
            disc(self.drawing, [x + side / 2.0, y + self.fit.line(line.size, line.bold)?.min(height) / 2.0], side, "@accent1", "@accent1", 0.0);
        }
        self.set(line, [x + indent, y, width - indent, height], ground, TextAlign::Left, VerticalAlign::Top)
    }

    /// A text in the middle of the height of its frame.
    fn words(&mut self, line: &Line, frame: [f64; 4], ground: &str, alignment: TextAlign) -> Result<()> { self.set(line, frame, ground, alignment, VerticalAlign::Middle) }

    fn set(&mut self, line: &Line, frame: [f64; 4], ground: &str, alignment: TextAlign, vertical: VerticalAlign) -> Result<()> {
        let color = self.drawing.readable_color(line.color, ground, self.fit.size(line.size), line.bold);
        self.put(line, &color, frame, alignment, vertical)
    }

    /// A text in a color that is settled.
    fn put(&mut self, line: &Line, color: &str, [x, y, width, height]: [f64; 4], alignment: TextAlign, vertical: VerticalAlign) -> Result<()> {
        if line.text.trim().is_empty() { return Ok(()); }
        let slack = self.fit.slack(&label(&line.text, line.size, color, line.bold), width, alignment == TextAlign::Center)?;
        let left = if alignment == TextAlign::Center { slack / 2.0 } else { 0.0 };
        self.drawing.name_next_at(line.place.clone(), format!("/data/{}", line.place.replace(['[', '.'], "/").replace(']', "")));
        self.drawing.text(&line.text, [x + left, y, width - slack, height], line.size, color, line.bold, alignment);
        if let Some(Element::Text { format, .. }) = self.drawing.elements.last_mut() { format.vertical = vertical; }
        Ok(())
    }

    /// The sentence that a figure comes down to, in the look that the design gives to messages.
    fn message(&mut self, line: &Line, frame: [f64; 4]) -> Result<()> {
        let ((fill, opacity), ground, color) = match self.look.surface {
            PartSurface::Open => return self.words(&line.in_color("@accent1"), frame, "@lt1", TextAlign::Center),
            PartSurface::Outline => (("@lt2", None), "@lt2".to_owned(), "@dk1"),
            PartSurface::Header => (("@dk1", None), "@dk1".to_owned(), "@lt1"),
            _ => (("@accent1", Some(VEIL)), mix("@accent1", self.fit.theme(), 1.0 - VEIL), "@dk1"),
        };
        let element = area(self.drawing.id(), frame, (fill, opacity), self.look.radius, None, 16.0);
        self.drawing.elements.push(element);
        let side = self.fit.padding(PADDING)[0];
        self.words(&line.in_color(color), inset([frame[0] + side, frame[1], frame[2] - 2.0 * side, frame[3]], self.fit.padding(HEAD)[1]), &ground, TextAlign::Center)
    }
}

/// The part of a frame that lies `padding` px below its upper and above its lower edge.
fn inset([x, y, width, height]: [f64; 4], padding: f64) -> [f64; 4] { [x, y + padding, width, height - 2.0 * padding] }

/// What the words in a box of this look stand on.
pub(super) fn ground(look: PartLook) -> &'static str { if matches!(look.surface, PartSurface::Outline | PartSurface::Open) { "@lt1" } else { "@lt2" } }

/// The box itself. The one that is `strong` stands on a little of the accent color, or has its frame in it.
pub(super) fn panel(drawing: &mut Drawing, frame: [f64; 4], look: PartLook, strong: bool, theme: &Theme) {
    let quiet = border(theme);
    let (fill, line) = match look.surface {
        PartSurface::Open => return,
        PartSurface::Outline => (("@lt1", None), Some(if strong { "@accent1" } else { quiet.as_str() })),
        PartSurface::Tint if strong => (("@accent1", Some(VEIL)), None),
        _ => (("@lt2", None), None),
    };
    let element = area(drawing.id(), frame, fill, look.radius, line, 16.0);
    drawing.elements.push(element);
}

/// The thin line between two neighbors without boxes.
pub(super) fn divide(drawing: &mut Drawing, frame: [f64; 4]) {
    let line = hairline(drawing.id(), frame, "@dk2", 0.4);
    drawing.elements.push(line);
}

/// The height of a text on lines `width` px long, and how many of its line ends make a reader stumble.
fn measured(fit: &Fit<'_>, line: &Line, width: f64) -> Result<(f64, usize)> {
    if line.text.trim().is_empty() { return Ok((0.0, 0)); }
    let width = width - indent(fit, line);
    let words = label(&line.text, line.size, "@dk1", line.bold);
    // A name reads best on one line, and has at most two. A sentence may take more, but a word that is longer than its line would be divided.
    let broken = if line.bold { usize::from(fit.breaks(&line.text, line.size, true, width)?) + 2 * usize::from(fit.least(&line.text, line.size, true)? > width) }
        else { 2 * usize::from(fit.overruns(&line.text, line.size, false, width)?) };
    Ok((fit.height(&words, width)?, broken + fit.poor(&words, width, false)?))
}

/// The room for the dot in front of an entry of a list.
fn indent(fit: &Fit<'_>, line: &Line) -> f64 { if line.dot { fit.wide(fit.size(line.size) * 0.9) } else { 0.0 } }

/// The space between neighbors, across and down. White space alone has to be wider than the space between areas.
pub(super) fn gaps(fit: &Fit<'_>, look: PartLook, columns: usize) -> [f64; 2] {
    let [across, down] = if look.surface == PartSurface::Open { [match columns { 0..=3 => 56.0, 4 => 44.0, _ => 36.0 }, 40.0] } else if columns > 3 { [16.0; 2] } else { [20.0; 2] };
    [fit.wide(across), fit.tall(down)]
}

/// The size of the number on a disc in front of a row.
fn numeral(sizes: [f64; 2]) -> f64 { (sizes[0] * 0.75).round() }

/// By how much the frames of a figure are smaller than its text needs at the smallest size.
fn squeezed(need: &Need) -> f64 { (need.available / need.height).clamp(0.05, 1.0) }
