//! Native tables: columns as wide as their content asks, numbers at the right edge, rows with room to breathe. The fills of the header and the
//! stripes are those that every table of the deck has. In a table that is about one column only that column has fills. Content slides have their
//! tables from here, and a table that somebody adds without a look of its own gets the same one (`dress`). The text of a cell stays as it was
//! written. Where it needs several lines, a wider margin at its right ends them where a reader pauses.
use crate::{
    composition_blocks::contrast,
    composition_pattern::lines,
    composition_rhythm::{settled, Look},
    design::{layout_theme, master_theme, slide_theme, Design, Theme},
    layout_patterns::heights::Need,
    model::{Deck, Element, Slide, TextAlign, TextFormat, VerticalAlign, validate_rows},
    preset_stages::ink,
    review::needed_contrast,
    rich_text::RunStyle,
    table_format::{default_color, default_fill, tracks, CellFormat, CellPadding, CellStyle, DimensionUnit, Dimensions, TableFormat},
    Error, Result,
};
use std::collections::HashMap;

/// Space between the text of a cell and the left and right edge of the cell.
const SIDE: f64 = 12.0;
/// What a column has beyond the width of its texts where there is room for it, as a part of that width. Another typeface or one digit more then need no
/// second line.
const RESERVE: f64 = 0.06;
const AROUND: CellPadding = CellPadding { left: SIDE, right: SIDE, top: 4.0, bottom: 4.0 };
/// What a text leaves free of the height of its cell before it takes a line more for the sake of its line ends.
const SPARE: f64 = 8.0;
/// The height up to which a row with one line of text grows where there is room. Taller rows fall apart into lines of their own.
const ROW: f64 = 60.0;
/// By how much a typeface may be wider than the one that is measured before the page is known.
const WIDER: f64 = 1.15;
/// By how much rows may be taller than that where the page has nothing else to fill it.
const AIRY: f64 = 1.2;

/// A table measured at one width and one text size.
pub(crate) struct Grid {
    pub size: f64,
    columns: Vec<f64>,
    /// Heights of the rows with the text just fitting, and with all the air they may have.
    rows: Vec<[f64; 2]>,
    numbers: Vec<bool>,
    highlight: Option<usize>,
    /// Whether the names of the rows in the first column are bold.
    named: bool,
    /// Numbers and short words that take a second line.
    pub broken: usize,
}

impl Grid {
    /// `vertical` is the height of the canvas as a multiple of 720 px; a `tight` table keeps only the least space above and below its text.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn measure(id: &str, rows: &[Vec<String>], highlight: Option<usize>, width: f64, size: f64, vertical: f64, tight: bool, theme: &Theme) -> Result<Self> {
        checked(id, rows, width)?;
        let format = TextFormat { font_family: Some("@minor".into()), ..Default::default() };
        let rulers = [false, true].map(|bold| crate::layout::Ruler::new(size, bold, &format, theme));
        let columns = columns(rows, highlight, width, [size, SIDE], |value, bold| Ok(rulers[usize::from(bold)].width(value)? + 1.0))?;
        Self::on(rows, highlight, columns, size, vertical, tight, true, theme)
    }

    /// The same table in the least room: columns of one width, and only the header bold.
    pub(crate) fn dense(id: &str, rows: &[Vec<String>], highlight: Option<usize>, width: f64, size: f64, vertical: f64, theme: &Theme) -> Result<Self> {
        let count = checked(id, rows, width)?;
        Self::on(rows, highlight, vec![width / count as f64; count], size, vertical, true, false, theme)
    }

    /// A table with columns of these widths.
    #[allow(clippy::too_many_arguments)]
    fn on(rows: &[Vec<String>], highlight: Option<usize>, columns: Vec<f64>, size: f64, vertical: f64, tight: bool, named: bool, theme: &Theme) -> Result<Self> {
        let (count, numbers) = (columns.len(), numbers(rows));
        let format = TextFormat { font_family: Some("@minor".into()), ..Default::default() };
        let margins = if tight { 10.0 } else { 16.0 } * vertical;
        let mut broken = 0;
        let mut heights = Vec::with_capacity(rows.len());
        for (row, cells) in rows.iter().enumerate() {
            let mut text = 0.0_f64;
            for (column, value) in cells.iter().enumerate() {
                let height = crate::layout::text_height(value, columns[column] - SIDE * 2.0, size, bold(row, column, count, highlight, named), &format, theme)?;
                if !value.contains('\n') && height > size * 1.6 && (numbers[column] && row > 0 || short(value)) { broken += 1; }
                text = text.max(height);
            }
            let least = (text + margins + 2.0).ceil();
            heights.push([least, (text + 30.0 * vertical).min((ROW * vertical).max(text + 22.0 * vertical)).round().max(least)]);
        }
        Ok(Self { size, columns, rows: heights, numbers, highlight, named, broken })
    }

    pub(crate) fn least(&self) -> f64 { self.rows.iter().map(|row| row[0]).sum() }

    pub(crate) fn need(&self) -> Need {
        let (least, ample) = (self.least(), self.rows.iter().map(|row| row[1]).sum::<f64>());
        Need { least, natural: ((least + ample) / 2.0).round(), ample, most: (ample * AIRY).round(), boxed: false }
    }

    /// The table at the top of `frame`, as tall as its rows want to be there.
    pub(crate) fn element(&self, id: String, frame: [f64; 4], rows: &[Vec<String>], theme: &Theme) -> Result<Element> {
        let need = self.need();
        let part = ((frame[3] - need.least) / (need.ample - need.least).max(1e-9)).clamp(0.0, 1.0);
        let airy = (frame[3] / need.ample.max(1.0)).clamp(1.0, AIRY);
        let heights: Vec<f64> = self.rows.iter().map(|[least, ample]| ((least + part * (ample - least)) * airy).floor()).collect();
        let margins = self.margins(rows, &heights, theme)?;
        let mut cells = cells(rows, &self.numbers, self.highlight, head(theme, self.size, true), &AROUND, &margins);
        for cell in &mut cells { if let Some(style) = &mut cell.style.text_style { style.bold = Some(self.bold(cell.row, cell.column)); } }
        let format = TableFormat { column_widths: Some(pixels(self.columns.clone())), row_heights: Some(pixels(heights.clone())), cells, ..Default::default() };
        Ok(Element::Table { id, x: frame[0], y: frame[1], width: frame[2], height: heights.iter().sum(), rows: rows.to_vec(), font_size: self.size, format })
    }

    fn bold(&self, row: usize, column: usize) -> bool { bold(row, column, self.columns.len(), self.highlight, self.named) }

    fn margins(&self, rows: &[Vec<String>], heights: &[f64], theme: &Theme) -> Result<Vec<f64>> {
        let room = |row: usize, column: usize| [self.columns[column] - SIDE * 2.0, heights[row] - AROUND.top - AROUND.bottom - SPARE];
        margins(rows, |row, column| (!self.numbers[column]).then(|| (self.size, self.bold(row, column), room(row, column))), theme)
    }

    /// Rows that fill `height` together: as high as each other, as far as their texts allow it. `None` where all of them are.
    fn filling(&self, height: f64) -> Option<Vec<f64>> {
        let least: Vec<f64> = self.rows.iter().map(|row| row[0]).collect();
        if least.iter().all(|one| one * least.len() as f64 <= height + 0.01 || (one - least[0]).abs() < 0.01) { return None; }
        let sum: f64 = least.iter().sum();
        if sum >= height { return Some(cut(&least, height)).filter(|heights| heights.iter().any(|one| (one - heights[0]).abs() >= 0.01)); }
        let mut level = height / least.len() as f64;
        // Rows that need more than the others leave them less.
        for _ in &least {
            let (own, open) = least.iter().fold((0.0, 0), |(own, open), least| if *least > level { (own + least, open) } else { (own, open + 1) });
            level = (height - own) / open.max(1) as f64;
        }
        let mut heights: Vec<f64> = least.iter().map(|least| least.max(level).floor()).collect();
        *heights.last_mut()? += height - heights.iter().sum::<f64>();
        Some(heights)
    }
}

pub(crate) fn pixels(values: Vec<f64>) -> Dimensions { Dimensions { unit: DimensionUnit::Absolute, values } }

/// The heights `needs` of rows in `available`. Where they have no room, the highest rows give up what is missing, so that a message names the
/// texts that are too long and not those in the rows beside them.
pub(crate) fn cut(needs: &[f64], available: f64) -> Vec<f64> {
    let mut sorted = needs.to_vec();
    sorted.sort_by(f64::total_cmp);
    let (mut left, mut level) = (available, f64::INFINITY);
    for (index, need) in sorted.iter().enumerate() {
        let part = left / (sorted.len() - index) as f64;
        if *need > part { level = part; break; }
        left -= need;
    }
    needs.iter().map(|need| need.min(level)).collect()
}

/// What the text of each cell leaves free at the right, row after row, so that its lines end where a reader pauses. `cell` answers the size of a
/// text, whether it is bold, and the width and the height that it has: it may take a line more there. It answers nothing for a text that does not start
/// at the left.
fn margins(rows: &[Vec<String>], cell: impl Fn(usize, usize) -> Option<(f64, bool, [f64; 2])>, theme: &Theme) -> Result<Vec<f64>> {
    let mut margins = Vec::with_capacity(rows.len() * rows[0].len());
    for (row, cells) in rows.iter().enumerate() {
        for (column, value) in cells.iter().enumerate() {
            let free = match cell(row, column) {
                Some((size, bold, [width, height])) if width > size && !value.trim().is_empty() => {
                    let look = Look { size, color: "@dk1", bold, major: false, align: TextAlign::Left, vertical: VerticalAlign::Middle };
                    width - settled(&lines(value), [width, height], look, theme)?.width
                }
                _ => 0.0,
            };
            margins.push(if free > 0.5 { free } else { 0.0 });
        }
    }
    Ok(margins)
}

/// What a table looks like beside the fills that every table has: text in the middle of its row, numbers at the right edge, and what says the
/// meaning of a cell in bold. `head` is the color of the words in its header, and `margins` what the text of each cell leaves free at the right beside
/// its `padding`.
pub(crate) fn cells(rows: &[Vec<String>], numbers: &[bool], highlight: Option<usize>, head: &str, padding: &CellPadding, margins: &[f64]) -> Vec<CellFormat> {
    rows.iter().enumerate().flat_map(|(row, cells)| cells.iter().enumerate().map(move |(column, _)| (row, column))).map(|(row, column)| {
        let named = (row == 0 && head != default_color(row)).then_some(head);
        let (fill, color) = match highlight {
            None => (None, named),
            // The header of the column keeps the look of every header, and the others step back to the page.
            Some(highlight) if highlight == column => ((row > 0).then_some("@lt2"), named),
            Some(_) => (Some("@lt1"), (row == 0).then_some("@dk1")),
        };
        CellFormat { row, column, style: CellStyle {
            fill: fill.filter(|fill| *fill != default_fill(row)).map(String::from), vertical: Some(VerticalAlign::Middle),
            padding: Some(CellPadding { right: padding.right + margins.get(row * numbers.len() + column).copied().unwrap_or(0.0), ..padding.clone() }),
            text_style: Some(RunStyle { font_family: Some("@minor".into()), bold: Some(strong(row, column, numbers.len(), highlight)), color: color.map(String::from), ..Default::default() }),
            text_format: numbers[column].then(|| TextFormat { alignment: TextAlign::Right, ..Default::default() }),
            ..Default::default()
        } }
    }).collect()
}

/// The color of words on the accent color in a table: white, or the ink of the theme where white is hard to read at their size.
pub(crate) fn head(theme: &Theme, size: f64, bold: bool) -> &'static str {
    if contrast("@lt1", "@accent1", theme) >= needed_contrast(size, bold) { "@lt1" } else { ink(theme) }
}

/// Brings the words on the accent color in a table, as a rule those of its header, from the first of two themes to the second. They change between
/// white and dark where they had what the first one asks for, or where nobody could read them any more. Another color was chosen by somebody and stays.
/// The tables in a group go with it.
pub(crate) fn settle_ink(element: &mut Element, themes: [&Theme; 2]) {
    let (rows, usual, format) = match element {
        Element::Table { rows, font_size, format, .. } => (rows, *font_size, format),
        Element::Group { children, .. } => { for child in children { settle_ink(child, themes); } return; }
        _ => return,
    };
    let mut changed = false;
    for (row, column) in (0..rows.len()).flat_map(|row| (0..rows[row].len()).map(move |column| (row, column))) {
        let mut style = format.cell_style(row, column);
        let covered = format.merge_at(row, column).is_some_and(|region| (region.row, region.column) != (row, column));
        if covered || style.fill.as_deref().unwrap_or(default_fill(row)) != "@accent1" { continue; }
        // Words that say no color are white in the header. On a fill of its own a cell gives them one that can be read.
        let silent = style.fill.is_none().then(|| default_color(row));
        let own = style.text_style.clone().unwrap_or_default();
        let next = |said: Option<&str>, run: &RunStyle| {
            let (said, size, bold) = (said.or(silent)?, run.font_size.or(own.font_size).unwrap_or(usual), run.bold.or(own.bold).unwrap_or(row == 0));
            let [had, to] = themes.map(|theme| head(theme, size, bold));
            let lost = || matches!(said, "@lt1" | "@dk1") && contrast(said, "@accent1", themes[1]) < needed_contrast(size, bold);
            (said != to && (said == had || lost())).then_some(to)
        };
        let whole = next(own.color.as_deref(), &own);
        if let Some(to) = whole { style.text_style.get_or_insert_with(Default::default).color = (silent != Some(to)).then(|| to.into()); }
        let mut turned = whole.is_some();
        let plain = style.text_style.as_ref().is_none_or(|style| style.color.is_none());
        for run in style.text_format.iter_mut().flat_map(|format| &mut format.paragraphs).flat_map(|line| &mut line.runs) {
            let Some(to) = run.style.color.as_deref().and_then(|said| next(Some(said), &run.style)) else { continue; };
            run.style.color = (!plain || silent != Some(to)).then(|| to.into());
            turned = true;
        }
        if !turned { continue; }
        style.text_style = style.text_style.filter(|style| *style != RunStyle::default());
        format.cells.retain(|cell| (cell.row, cell.column) != (row, column));
        if style != CellStyle::default() { format.cells.push(CellFormat { row, column, style }); }
        changed = true;
    }
    if changed { format.cells.sort_by_key(|cell| (cell.row, cell.column)); }
}

/// `settle_ink` for the tables of a deck that had the design `previous`, on every slide that has other colors now. Those in a group are the matter of its part. Where
/// colors with the digits of a slot get its name, call it after that: it judges the words by the fill that their cell has then.
pub(crate) fn settle_inks(deck: &mut Deck, previous: &Design) {
    let Some(design) = &deck.design else { return; };
    for slide in &mut deck.slides {
        let id = slide.layout_id.as_deref();
        // A slide can be on a layout that is new. It had the theme that the master of this layout had, or that of the deck.
        let was = match design.layout_or_first(id).filter(|_| id.is_some_and(|id| previous.layouts.iter().all(|layout| layout.id != id))) {
            Some(layout) => master_theme(previous, &layout.master_id),
            None => layout_theme(previous, id),
        };
        let themes = [was, layout_theme(design, id)];
        settle_slide_inks(slide, themes);
    }
}

/// `settle_inks` for a slide that had the first of two themes and gets the second.
pub(crate) fn settle_slide_inks(slide: &mut Slide, themes: [&Theme; 2]) {
    if themes[0].colors == themes[1].colors { return; }
    for table in slide.elements.iter_mut().filter(|element| is_table(element)) { settle_ink(table, themes); }
}

/// Leaves the color of these words out of a drawing, so that it says the same things in every theme.
pub(crate) fn without_ink(element: &mut Element) {
    match element {
        Element::Group { children, .. } => children.iter_mut().for_each(without_ink),
        Element::Table { format, .. } => for style in format.cells.iter_mut().filter(|cell| cell.row == 0 && cell.style.fill.is_none()).filter_map(|cell| cell.style.text_style.as_mut()) { style.color = None; },
        _ => {}
    }
}

/// Gives this look to every new table that comes without cells of its own. Its frame stays, and so do columns, rows and merges that somebody has
/// set. A table that has room for its texts only without the look goes without it. Tables in groups belong to what somebody has drawn.
pub(crate) fn dress(added: &mut [Element], theme: &Theme, vertical: f64) {
    for element in added {
        if let Some(dressed) = dressed(element, theme, vertical) { *element = dressed; }
    }
}

/// Gives a new table on a smaller page, which has these shares of the sides of the usual one, the margins and the letters with which it has room for its header and for
/// a line in each of its rows. The letters are no smaller than they have to be: at first the header has one line, and then its words stay whole. Nobody knows the typeface of
/// the page here, which may be wider, so some room is left. `false` if not even letters of the size `least` have room.
pub(crate) fn settle(table: &mut Element, [across, down]: [f64; 2], least: f64, theme: &Theme) -> Result<bool> {
    let Element::Table { width, height, rows, font_size, format, .. } = table else { return Ok(true); };
    for padding in format.cells.iter_mut().filter_map(|cell| cell.style.padding.as_mut()) {
        *padding = CellPadding { left: padding.left * across, right: padding.right * across, top: padding.top * down, bottom: padding.bottom * down };
    }
    let (columns, have) = (tracks(format.column_widths.as_ref(), rows[0].len(), *width)?, tracks(format.row_heights.as_ref(), rows.len(), *height)?);
    let sizes: Vec<f64> = std::iter::successors(Some(*font_size), |size| Some(size - 1.0)).take_while(|size| *size >= least).collect();
    for (one_line, size) in [true, false].into_iter().flat_map(|one_line| sizes.iter().map(move |size| (one_line, *size))) {
        let (mut needs, mut fits) = (vec![0.0_f64; rows.len()], true);
        for (row, cells) in rows.iter().enumerate() {
            for (column, value) in cells.iter().enumerate() {
                // An empty cell gets a word later.
                let value = if value.is_empty() { "A" } else { value.as_str() };
                let style = format.cell_style(row, column);
                let (padding, bold) = (style.padding.clone().unwrap_or(AROUND), strong(row, column, columns.len(), None));
                let wide = (columns[column] - padding.left - padding.right) / WIDER;
                let whole = |words: &str| Ok::<_, crate::Error>(crate::layout::text_width(words, size, bold, &style.text(words), theme)? <= wide);
                fits &= whole(value)? || !one_line && value.split_whitespace().map(whole).collect::<Result<Vec<_>>>()?.into_iter().all(|whole| whole);
                if fits { needs[row] = needs[row].max(crate::layout::text_height(value, wide, size, bold, &style.text(value), theme)? + padding.top + padding.bottom); }
            }
        }
        let air = (*height - needs.iter().sum::<f64>()) / needs.len() as f64;
        if !fits || air < 0.0 { continue; }
        *font_size = size;
        if needs.iter().zip(&have).any(|(need, have)| need > have) { format.row_heights = Some(pixels(needs.iter().map(|need| need + air).collect())); }
        return Ok(true);
    }
    Ok(false)
}

/// Whether `dress` has something to do among these elements.
pub(crate) fn plain(elements: &[Element]) -> bool { elements.iter().any(|element| matches!(element, Element::Table { format, .. } if format.cells.is_empty())) }

fn dressed(element: &Element, theme: &Theme, vertical: f64) -> Option<Element> {
    let Element::Table { id, x, y, width, height, rows, font_size, format } = element else { return None; };
    crate::table_format::validate_element(element).ok()?;
    if !format.cells.is_empty() { return None; }
    let mut format = format.clone();
    let mut margins = Vec::new();
    // The texts of merged cells have the width of several columns, so nothing is measured there.
    if format.merges.is_empty() {
        let across = |value: &str, bold: bool| Ok(crate::layout::text_width(value, *font_size, bold, &TextFormat { font_family: Some("@minor".into()), ..Default::default() }, theme)? + 1.0);
        let columns = match &format.column_widths {
            None => columns(rows, None, *width, [*font_size, SIDE], across),
            Some(given) => given.resolve(rows[0].len(), *width),
        }.ok()?;
        // A column that has no room for a character beside its padding is somebody's own arrangement.
        if columns.iter().any(|column| *column < SIDE * 2.0 + *font_size) { return None; }
        let grid = Grid::on(rows, None, columns, *font_size, vertical, true, true, theme).ok()?;
        // Columns that are as wide as each other are what a table has without tracks.
        if format.column_widths.is_none() && grid.columns.iter().any(|column| (column - grid.columns[0]).abs() > 0.5) { format.column_widths = Some(pixels(grid.columns.clone())); }
        if format.row_heights.is_none() { format.row_heights = grid.filling(*height).map(pixels); }
        margins = grid.margins(rows, &tracks(format.row_heights.as_ref(), rows.len(), *height).ok()?, theme).ok()?;
    }
    let mut cells = cells(rows, &numbers(rows), None, head(theme, *font_size, true), &AROUND, &margins);
    cells.retain(|cell| format.merge_at(cell.row, cell.column).is_none_or(|region| (region.row, region.column) == (cell.row, cell.column)));
    format.cells = cells;
    let dressed = Element::Table { id: id.clone(), x: *x, y: *y, width: *width, height: *height, rows: rows.clone(), font_size: *font_size, format };
    let overflows = |element: &Element| crate::layout::first_overflow(std::slice::from_ref(element), theme).map_or(true, |found| found.is_some());
    (!overflows(&dressed) || overflows(element)).then_some(dressed)
}

/// The right margin of a cell beside the space at the left of its text: what composing leaves free there, what is free, and whether the space at the
/// other sides is that of composing.
#[derive(Clone, Copy)]
struct Margin { wanted: f64, free: f64, usual: bool }

fn near(one: f64, other: f64) -> bool { (one - other).abs() < 0.01 }

/// Whether the cells of a table have the space around their texts that composing leaves there, or have it stretched with their table.
fn of_composing(format: &TableFormat) -> bool {
    let around: Vec<&CellPadding> = format.cells.iter().filter_map(|cell| cell.style.padding.as_ref()).collect();
    let Some(first) = around.first() else { return false; };
    let alike = |padding: &CellPadding| near(padding.left, first.left) && near(padding.top, first.top) && near(padding.bottom, first.bottom);
    let stretched = || first.top > 0.0 && near(first.left / first.top, SIDE / AROUND.top) || around.iter().any(|padding| padding.right > padding.left + 0.5);
    around.iter().any(|padding| usual(padding)) || around.iter().all(|padding| alike(padding)) && stretched()
}

fn usual(padding: &CellPadding) -> bool { near(padding.left, SIDE) && near(padding.top, AROUND.top) && near(padding.bottom, AROUND.bottom) }

/// The margins of the cells of a table, row after row. A cell whose text does not start at the left or has a font of its own is no matter of them.
/// `None` for a table that has no margins of composing, such as one with merged cells.
fn known(table: &Element, theme: &Theme) -> Result<Option<Vec<Option<Margin>>>> {
    let Element::Table { width, height, rows, font_size, format, .. } = table else { return Ok(None); };
    // Whoever stretches a table with its cells stretches the space around all texts alike.
    if !format.merges.is_empty() || !of_composing(format) { return Ok(None); }
    let count = rows[0].len();
    let (widths, heights) = (tracks(format.column_widths.as_ref(), count, *width)?, tracks(format.row_heights.as_ref(), rows.len(), *height)?);
    let styles: Vec<CellStyle> = (0..rows.len() * count).map(|cell| format.cell_style(cell / count, cell % count)).collect();
    let looks: Vec<Option<(f64, bool, [f64; 2])>> = styles.iter().enumerate().map(|(cell, style)| {
        let (text, padding) = (style.text_style.clone().unwrap_or_default(), style.padding.as_ref().unwrap_or(&AROUND));
        let starts = style.text_format.as_ref().is_none_or(|format| format.alignment == TextAlign::Left && format.paragraphs.is_empty());
        let room = [widths[cell % count] - padding.left * 2.0, heights[cell / count] - padding.top - padding.bottom - SPARE];
        // The header is bold without saying so.
        (starts && text.font_family.as_deref().is_none_or(|family| family == "@minor")).then(|| (text.font_size.unwrap_or(*font_size), text.bold.unwrap_or(cell < count), room))
    }).collect();
    let wanted = margins(rows, |row, column| looks[row * count + column], theme)?;
    Ok(Some(wanted.into_iter().zip(&styles).zip(&looks).map(|((wanted, style), look)| look.map(|_| match &style.padding {
        Some(padding) => Margin { wanted, free: padding.right - padding.left, usual: usual(padding) },
        None => Margin { wanted, free: f64::INFINITY, usual: false },
    })).collect()))
}

/// Which cells have the margins of composing. In a table that was stretched with its cells only all of them together tell that.
fn composed(cells: &[Option<Margin>]) -> Vec<bool> {
    let fits = |margin: &Margin| (margin.free - margin.wanted).abs() <= 0.5;
    let all = cells.iter().flatten().all(fits) && cells.iter().flatten().any(|margin| margin.wanted > 0.5);
    cells.iter().map(|cell| cell.is_none_or(|margin| fits(&margin) && (margin.usual || all))).collect()
}

/// Whether two tables have all in common that the margins of their cells go by.
fn same_table(one: &Element, other: &Element) -> bool {
    let (Element::Table { width, height, rows, font_size, format, .. }, Element::Table { width: wide, height: high, rows: words, font_size: size, format: look, .. }) = (one, other) else { return false; };
    [width, height, font_size] == [wide, high, size] && rows == words && format == look
}

/// The cells of the table `now` with new margins where composing has set those that they had in `was`, and where the edit has not set others itself.
/// With other rows or columns than before they get them only if all had the margins of composing. `None` where all stays.
fn renewed([was, now]: [&Element; 2], [old, new]: [&Theme; 2]) -> Result<Option<Vec<CellFormat>>> {
    let (Element::Table { width: old_width, height: old_height, rows: old_rows, format: old_format, .. }, Element::Table { width, height, rows, format, .. }) = (was, now) else { return Ok(None); };
    let Some(had) = known(was, old)? else { return Ok(None); };
    let (composed, count) = (composed(&had), rows[0].len());
    let same = rows.len() == old_rows.len() && count == old_rows[0].len();
    if !composed.iter().any(|composed| *composed) || !same && !composed.iter().all(|composed| *composed) { return Ok(None); }
    let Some(have) = known(now, new)? else { return Ok(None); };
    let like = |old: &CellPadding, padding: &CellPadding, [across, down]: [f64; 2]| near(old.left * across, padding.left) && near(old.top * down, padding.top) && near(old.bottom * down, padding.bottom);
    let kept = |cell: &CellFormat, padding: &CellPadding| if same {
        let stretch = [width / old_width, height / old_height];
        old_format.cell_style(cell.row, cell.column).padding.is_some_and(|old| [[1.0, 1.0], stretch].into_iter().any(|by| like(&old, padding, by) && near(old.right * by[0], padding.right)))
    } else {
        old_format.cells.iter().find_map(|cell| cell.style.padding.as_ref()).is_some_and(|old| like(old, padding, [1.0, 1.0]))
    };
    let mut cells = format.cells.clone();
    for cell in &mut cells {
        let at = cell.row * count + cell.column;
        let (Some(Some(margin)), Some(padding)) = (have.get(at), &cell.style.padding) else { continue; };
        if (margin.free - margin.wanted).abs() <= 0.01 || same && !composed.get(at).is_some_and(|composed| *composed) || !kept(cell, padding) { continue; }
        cell.style.padding = Some(CellPadding { right: padding.left + margin.wanted, ..padding.clone() });
    }
    Ok((cells != format.cells).then_some(cells))
}

/// How many cells of a table have too little room: numbers and short words on a second line, and texts that are higher than their row.
fn crowded(table: &Element, theme: &Theme) -> Result<usize> {
    let Element::Table { rows, .. } = table else { return Ok(0); };
    let (numbers, count) = (numbers(rows), rows[0].len());
    Ok(crate::layout::cells(table, theme)?.iter().enumerate().filter(|(at, cell)| {
        let (row, column) = (at / count, at % count);
        let value = &rows[row][column];
        cell.overflow || cell.lines > 1 && !value.contains('\n') && (numbers[column] && row > 0 || short(value))
    }).count())
}

/// The rows of a table as high as their texts need them (`least`), where some are too low for that. The others give the height: the more one has to spare,
/// the more it gives. `None` where all have room, or too little is there.
fn raised(least: &[f64], have: &[f64]) -> Option<Vec<f64>> {
    let (count, total) = (least.len() as f64, have.iter().sum::<f64>());
    let spare: Vec<f64> = have.iter().zip(least).map(|(have, least)| have - least).collect();
    let (low, rest) = (spare.iter().filter(|spare| **spare < 0.0).count() as f64, spare.iter().sum::<f64>());
    if low == 0.0 || rest < 0.0 { return None; }
    // A row that grows gets the share of the air that all rows would have alike, but no more than the least that another one has.
    let air = spare.iter().copied().filter(|spare| *spare >= 0.0).fold(rest / count, f64::min);
    let given = spare.iter().filter(|spare| **spare >= 0.0).sum::<f64>();
    let share = if given > 0.0 { (rest - air * low) / given } else { 0.0 };
    let mut heights: Vec<f64> = least.iter().zip(&spare).map(|(least, spare)| (least + if *spare < 0.0 { air } else { spare * share } + 1e-6).floor()).collect();
    heights[0] += total - heights.iter().sum::<f64>();
    Some(heights)
}

/// The table with these columns, and with rows that have room for their texts then.
fn with_columns(table: &Element, columns: Vec<f64>, theme: &Theme) -> Result<Element> {
    let mut table = table.clone();
    if let Element::Table { format, .. } = &mut table { format.column_widths = Some(pixels(columns)); }
    let measured = crate::layout::cells(&table, theme)?;
    if let Element::Table { height, rows, format, .. } = &mut table {
        let least: Vec<f64> = measured.chunks(rows[0].len()).enumerate().map(|(row, cells)| cells.iter().enumerate().map(|(column, cell)| {
            let around = format.cell_style(row, column).padding.map_or(12.0, |padding| padding.top + padding.bottom);
            f64::from(cell.measured_height) + around + 2.0
        }).fold(0.0, f64::max).ceil()).collect();
        if let Some(heights) = raised(&least, &tracks(format.row_heights.as_ref(), rows.len(), *height)?) { format.row_heights = Some(pixels(heights)); }
    }
    Ok(table)
}

/// The table `now` with columns and rows that have room for its texts again, where an edit or another typeface has put a number or a short word on a second
/// line, or a text into a row that is too low for it. The columns get what they need from those that have more, and where that does not help all of them
/// are set as composing would set them. A table whose columns or rows the edit itself has set stays, and so does one that composing has not made.
fn refit([was, now]: [&Element; 2], [old, new]: [&Theme; 2]) -> Result<Option<Element>> {
    let (Element::Table { width: before, height: high, rows: words, format: had, .. }, Element::Table { width, height, rows, font_size, format, .. }) = (was, now) else { return Ok(None); };
    if !had.merges.is_empty() || !format.merges.is_empty() || !of_composing(had) { return Ok(None); }
    let count = rows[0].len();
    let columns = tracks(format.column_widths.as_ref(), count, *width)?;
    let set = |had: Vec<f64>, have: &[f64], stretch: f64| had.len() == have.len() && had.iter().zip(have).any(|(had, have)| (had * stretch - have).abs() > 0.01);
    if set(tracks(had.column_widths.as_ref(), words[0].len(), *before)?, &columns, width / before) { return Ok(None); }
    if set(tracks(had.row_heights.as_ref(), words.len(), *high)?, &tracks(format.row_heights.as_ref(), rows.len(), *height)?, height / high) { return Ok(None); }
    let mut left = crowded(now, new)?;
    if left == 0 || left <= crowded(was, old)? { return Ok(None); }
    let side = format.cells.iter().find_map(|cell| cell.style.padding.as_ref()).map_or(SIDE, |padding| padding.left);
    let needs = Needs::of(rows, [*font_size, side], |row, column| Ok(crate::layout::text_width(&rows[row][column], *font_size, row == 0, &format.cell_style(row, column).text(&rows[row][column]), new)? + 1.0))?;
    let mut found = None;
    for columns in [needs.widened(&columns), Some(columns), Some(needs.columns(*width))].into_iter().flatten() {
        let table = with_columns(now, columns, new)?;
        let crowded = crowded(&table, new)?;
        if crowded < left { (left, found) = (crowded, Some(table)); }
        if left == 0 { break; }
    }
    Ok(found)
}

/// What `follow` makes of one table. `None` where all stays.
fn brought([was, now]: [&Element; 2], themes: [&Theme; 2]) -> Result<Option<Element>> {
    let renewed = |table: Option<Element>| -> Result<Option<Element>> {
        let Some(cells) = renewed([was, table.as_ref().unwrap_or(now)], themes)? else { return Ok(table); };
        let mut next = table.unwrap_or_else(|| now.clone());
        if let Element::Table { format, .. } = &mut next { format.cells = cells; }
        Ok(Some(next))
    };
    // A text may have a line too many only because of the margin that its line ends had before. Without that one the columns and the rows can stay.
    if let Some(table) = renewed(None)? {
        if crowded(&table, themes[1])? <= crowded(was, themes[0])? { return Ok(Some(table)); }
    }
    renewed(refit([was, now], themes)?)
}

fn is_table(element: &Element) -> bool { matches!(element, Element::Table { .. }) }

/// The slides of a deck that have tables, with nothing else on them, for `follow` and `overflowing`.
pub(crate) fn tables(deck: &mut Deck) -> Deck {
    let slides = deck.slides.iter_mut().filter(|slide| slide.elements.iter().any(is_table)).map(|slide| crate::model::sketch(slide, is_table)).collect();
    crate::model::sketched(deck, slides)
}

/// The tables whose texts had room in `before` and have none in `after`: the page, the ID and the cells, counted from 1.
pub(crate) fn overflowing(before: &Deck, after: &Deck) -> Vec<(usize, String, Vec<String>)> {
    let usual = Theme::default();
    let cells = |deck: &Deck, slide: &Slide, table: &Element| -> Vec<String> {
        let measured = crate::layout::cells(table, slide_theme(slide, deck.design.as_ref()).unwrap_or(&usual)).unwrap_or_default();
        measured.into_iter().filter(|cell| cell.overflow).map(|cell| cell.element_id[table.bounds().0.len()..].to_owned()).collect()
    };
    let earlier: HashMap<&str, &Slide> = before.slides.iter().map(|slide| (slide.id.as_str(), slide)).collect();
    after.slides.iter().enumerate().filter_map(|(page, slide)| Some((page, slide, *earlier.get(slide.id.as_str())?))).flat_map(|(page, slide, previous)| {
        slide.elements.iter().filter(|element| is_table(element)).filter_map(|now| {
            let was = previous.elements.iter().find(|element| element.bounds().0 == now.bounds().0)?;
            let found = cells(after, slide, now);
            (!found.is_empty() && cells(before, previous, was).is_empty()).then(|| (page, now.bounds().0.to_owned(), found))
        }).collect::<Vec<_>>()
    }).collect()
}

/// Brings tables that composing has set to what an edit has made of them, with other words, another size or another typeface. Numbers and short words stay on
/// one line as long as another column has room to give (`refit`), and lines end where a reader pauses. Answers whether it has changed any.
pub(crate) fn follow(before: &Deck, after: &mut Deck) -> bool {
    let earlier: HashMap<&str, &Slide> = before.slides.iter().map(|slide| (slide.id.as_str(), slide)).collect();
    let (mut found, usual) = (Vec::new(), Theme::default());
    for (index, slide) in after.slides.iter().enumerate().filter(|(_, slide)| slide.elements.iter().any(is_table)) {
        let Some(previous) = earlier.get(slide.id.as_str()) else { continue; };
        let (old, new) = (slide_theme(previous, before.design.as_ref()).unwrap_or(&usual), slide_theme(slide, after.design.as_ref()).unwrap_or(&usual));
        for (place, now) in slide.elements.iter().enumerate().filter(|(_, element)| is_table(element)) {
            let Some(was) = previous.elements.iter().find(|element| is_table(element) && element.bounds().0 == now.bounds().0) else { continue; };
            if same_table(was, now) && old.fonts.minor == new.fonts.minor && old.fonts.east_asian == new.fonts.east_asian { continue; }
            // A table that cannot be measured, as with a font that is not there, keeps what it has. The checks of the edit say what is wrong with it.
            if let Ok(Some(table)) = brought([was, now], [old, new]) { found.push((index, place, table)); }
        }
    }
    let any = !found.is_empty();
    for (slide, place, table) in found { after.slides[slide].elements[place] = table; }
    any
}

/// Which columns say amounts. The first one says what they are amounts of.
pub(crate) fn numbers(rows: &[Vec<String>]) -> Vec<bool> { (0..rows[0].len()).map(|column| column > 0 && amounts(rows.iter().skip(1).map(|row| row[column].as_str()))).collect() }

/// Columns as wide as their content asks. `across` answers how wide a text is on one line, in bold or not, and `side` is the space on each
/// side of it.
pub(crate) fn columns(rows: &[Vec<String>], highlight: Option<usize>, width: f64, [size, side]: [f64; 2], across: impl Fn(&str, bool) -> Result<f64>) -> Result<Vec<f64>> {
    let count = rows[0].len();
    Ok(Needs::of(rows, [size, side], |row, column| across(&rows[row][column], strong(row, column, count, highlight)))?.columns(width))
}

/// What the columns of a table need, first with the reserve and then without it: the widths at which none of their texts wraps, and those at which they
/// still read well.
struct Needs { natural: [Vec<f64>; 2], floors: [Vec<f64>; 2], numbers: Vec<bool> }

impl Needs {
    /// `across` answers how wide the text of a cell is on one line.
    fn of(rows: &[Vec<String>], [size, side]: [f64; 2], across: impl Fn(usize, usize) -> Result<f64>) -> Result<Self> {
        let none = || [vec![0.0_f64; rows[0].len()], vec![0.0_f64; rows[0].len()]];
        let mut needs = Self { natural: none(), floors: none(), numbers: numbers(rows) };
        for (row, cells) in rows.iter().enumerate() {
            for (column, value) in cells.iter().enumerate() {
                let text = across(row, column)?;
                for (at, share) in [1.0 + RESERVE, 1.0].into_iter().enumerate() {
                    let wide = text * share + side * 2.0;
                    // What a column of numbers is called may take two lines, as the name of any other column.
                    let least = narrowest(value, wide, [size, side], needs.numbers[column] && row > 0);
                    needs.natural[at][column] = needs.natural[at][column].max(wide);
                    needs.floors[at][column] = needs.floors[at][column].max(least);
                }
            }
        }
        Ok(needs)
    }

    /// The columns of a table of this width.
    fn columns(&self, width: f64) -> Vec<f64> {
        let sum = |widths: &[f64]| widths.iter().sum::<f64>();
        let kind = |natural: &[f64]| if sum(&alike(natural, &self.numbers)) <= width { 0 } else { 1 + usize::from(sum(natural) > width) };
        // The reserve neither wraps a text nor makes columns unequal, and where not even the short words have room there is none.
        let at = usize::from(kind(&self.natural[1]) < kind(&self.natural[0]) || sum(&self.floors[0]) >= width);
        widths(&self.natural[at], &self.floors[at], &self.numbers, width)
    }

    /// These columns, but those that are too narrow for a number or a short word as wide as that needs, at the cost of the ones that have more than they
    /// need. `None` where all are wide enough, or where the others have too little to give.
    fn widened(&self, columns: &[f64]) -> Option<Vec<f64>> {
        let narrow: Vec<bool> = columns.iter().zip(&self.floors[1]).map(|(width, floor)| *width < floor - 0.01).collect();
        if !narrow.contains(&true) { return None; }
        self.floors.iter().find_map(|floors| {
            let gap = |open: bool| -> f64 { columns.iter().zip(floors).zip(&narrow).filter(|(_, narrow)| **narrow == open).map(|((width, floor), _)| if open { floor.ceil() - width } else { (width - floor).max(0.0) }).sum() };
            let (lack, spare) = (gap(true), gap(false));
            if lack > spare { return None; }
            let mut next: Vec<f64> = columns.iter().zip(floors).zip(&narrow).map(|((width, floor), narrow)| if *narrow { floor.ceil() } else { width - (width - floor).max(0.0) * lack / spare }).collect();
            // Whole pixels, and what rounding leaves goes to the widest of those that give.
            for (width, narrow) in next.iter_mut().zip(&narrow) { if !narrow { *width = width.floor(); } }
            let widest = (0..next.len()).filter(|column| !narrow[*column]).reduce(|one, other| if next[other] > next[one] { other } else { one })?;
            next[widest] += columns.iter().sum::<f64>() - next.iter().sum::<f64>();
            Some(next)
        })
    }
}

/// The header and the first column say what a cell means, so they are bold, and so is the column that the table is about.
pub(crate) fn strong(row: usize, column: usize, columns: usize, highlight: Option<usize>) -> bool { row == 0 || column == 0 && columns > 1 || highlight == Some(column) }

/// A word, an amount or a date that loses its shape on two lines.
fn short(value: &str) -> bool { value.chars().count() <= 8 && !value.contains(char::is_whitespace) || amount(value).is_some() || date(value) }

/// A date or a time: digits with the signs that stand between them, as in "2027/06/30", "2027-06-30", "14:00" and "2027年6月30日".
fn date(value: &str) -> bool {
    let digit = |character: char| character.is_ascii_digit() || ('\u{ff10}'..='\u{ff19}').contains(&character);
    let value = value.trim();
    value.chars().count() <= 12 && value.starts_with(digit) && value.chars().any(|character| !digit(character)) && value.chars().all(|character| digit(character) || "/-.:\u{ff0f}\u{ff0e}\u{ff1a}\u{5e74}\u{6708}\u{65e5}\u{6642}\u{5206}".contains(character))
}

/// `strong` in a table whose rows may do without bold names.
fn bold(row: usize, column: usize, columns: usize, highlight: Option<usize>, named: bool) -> bool { strong(row, column, if named { columns } else { 1 }, highlight) }

/// The number of columns of a table that has room for more than the space around its texts.
fn checked(id: &str, rows: &[Vec<String>], width: f64) -> Result<usize> {
    validate_rows(rows)?;
    let count = rows[0].len();
    if width / count as f64 <= SIDE * 2.0 { return Err(Error::Invalid(format!("table {id} is too narrow for its cell padding"))); }
    Ok(count)
}

/// Down to this width a column still reads well: numbers and short words stay in one piece, a longer text has a few words on each line.
fn narrowest(value: &str, natural: f64, [size, side]: [f64; 2], number: bool) -> f64 {
    if number || short(value) { return natural; }
    let word = value.split(|character: char| character.is_whitespace() || character >= '\u{2e80}').map(|word| word.chars().count()).max().unwrap_or(0) as f64;
    natural.min((word * 0.62 * size).max(6.0 * size) + side * 2.0)
}

/// The part of the widest column that another one has at least to say the same kind of thing, and where one says amounts and the other does not.
const ALIKE: [f64; 2] = [1.0 / 3.0, 0.75];

/// The natural widths with columns behind the first equally wide that say the same kind of thing: what is compared, or amounts. Amounts beside a
/// column of sentences stay close together.
fn alike(natural: &[f64], numbers: &[bool]) -> Vec<f64> {
    let mut widths = natural.to_vec();
    let mut left: Vec<usize> = (1..natural.len()).collect();
    while let Some(widest) = left.iter().copied().reduce(|one, other| if natural[other] > natural[one] { other } else { one }) {
        left.retain(|column| {
            let alike = natural[*column] >= natural[widest] * ALIKE[usize::from(numbers[*column] != numbers[widest])];
            if alike { widths[*column] = natural[widest]; }
            !alike
        });
    }
    widths
}

/// Column widths in whole pixels that add up to `width`. Columns that say the same kind of thing are equally wide where all of them fit that way.
/// Where text has to wrap, a column gets more the longer its text is.
fn widths(natural: &[f64], floors: &[f64], numbers: &[bool], width: f64) -> Vec<f64> {
    let sum = natural.iter().sum::<f64>();
    let alike = alike(natural, numbers);
    let even: f64 = alike.iter().sum();
    let mut widths: Vec<f64> = if even <= width {
        alike.iter().map(|value| value * width / even).collect()
    } else if sum <= width { natural.iter().map(|value| value * width / sum).collect() } else {
        let least: f64 = floors.iter().sum();
        // Where a long word has no room, its own column gives way and not the short words beside it.
        if least >= width { cut(floors, width) }
        else { natural.iter().zip(floors).map(|(natural, floor)| floor + (natural - floor) * (width - least) / (sum - least)).collect() }
    };
    for value in widths.iter_mut() { *value = value.floor().max(1.0); }
    // What rounding leaves goes to the first column, which has text on its left edge.
    widths[0] += width - widths.iter().sum::<f64>();
    widths
}

/// Whether the cells of a column say amounts in one unit, so that their digits line up at the right. Where the units differ, the rows are criteria
/// that a reader compares from column to column. A cell may be empty or a dash, and a number without a unit goes with any other.
fn amounts<'a>(cells: impl Iterator<Item = &'a str>) -> bool {
    let (mut found, mut common) = (false, String::new());
    for cell in cells.map(str::trim).filter(|cell| !cell.is_empty() && !["-", "\u{2013}", "\u{2014}", "\u{2015}", "\u{2212}", "\u{ff0d}", "n/a", "N/A"].contains(cell)) {
        let Some(unit) = amount(cell) else { return false };
        found = true;
        if common.is_empty() { common = unit; } else if !unit.is_empty() && unit != common { return false; }
    }
    found
}

/// The unit of an amount: digits with a sign, a currency and a short unit, such as "1,200万円", "+3.5 %", "▲12件" or "1 億 2,000 万円". It is empty
/// for a bare number. `None` for anything else: dates, times and ranges are not amounts.
fn amount(value: &str) -> Option<String> {
    let digit = |character: char| character.is_ascii_digit() || ('\u{ff10}'..='\u{ff19}').contains(&character);
    let mut rest = value.trim_start_matches(|character: char| "+-\u{2212}\u{2013}\u{b1}\u{25b2}\u{25b3}\u{25bc}\u{25bd}(\u{ff08}\u{7d04}\u{a5}\u{ffe5}$\u{20ac}\u{a3} ".contains(character));
    let currency = value[..value.len() - rest.len()].chars().find_map(|character| match character { '\u{a5}' | '\u{ffe5}' => Some('円'), '$' | '\u{20ac}' | '\u{a3}' => Some(character), _ => None });
    let mut year = true;
    let unit = loop {
        if !rest.starts_with(digit) { return None; }
        let number: String = rest.chars().take_while(|character| digit(*character) || matches!(character, ',' | '.' | '\u{ff0c}' | '\u{ff0e}')).collect();
        rest = rest[number.len()..].trim_start();
        // Japanese goes on with the rest of the number behind each power of ten thousand.
        let Some(more) = rest.strip_prefix(['兆', '億', '万']).map(str::trim_start).filter(|more| more.starts_with(digit)) else {
            year &= number.chars().count() == 4 && rest.starts_with('年');
            break rest.trim_end().trim_end_matches([')', '\u{ff09}']);
        };
        (rest, year) = (more, false);
    };
    if unit.chars().count() > 5 || year || unit.starts_with('月') || unit.chars().any(|character| digit(character) || matches!(character, '-' | '/' | ':' | '~' | '\u{301c}' | '\u{ff5e}' | '\u{2013}')) { return None; }
    // Money is money, whether it is counted in units or in millions, and the same goes for people or visits.
    if let Some(currency) = currency { return Some(currency.into()); }
    let unit: String = unit.chars().filter(|character| !character.is_whitespace()).map(|character| match character { '\u{ff05}' => '%', '増' => '減', _ => character }).collect();
    let unit = unit.trim_start_matches(['千', '百', '万', '億', '兆']);
    Some(match unit { "k" | "K" | "M" | "B" | "bn" => "", _ if unit.is_ascii() && unit.len() > 2 => unit.trim_end_matches('s'), _ => unit }.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(value: &[&[&str]]) -> Vec<Vec<String>> { value.iter().map(|row| row.iter().map(|cell| (*cell).to_owned()).collect()).collect() }

    fn grid(value: &[&[&str]], width: f64, size: f64) -> Grid { Grid::measure("t", &rows(value), None, width, size, 1.0, false, &Theme::default()).unwrap() }

    #[test]
    fn amounts_are_told_from_dates_ranges_and_words() {
        for value in ["1,200万円", "+3.5 %", "▲12件", "¥980", "98", "0.4 pt", "(120)", "約3時間", "１２人", "1 億 2,000 万円", "3兆5,000億円", "2万5,000人", "24 か月"] { assert!(amount(value).is_some(), "{value}"); }
        for value in ["2026年", "4月", "10:30", "3〜5日", "2026-04", "Q1", "高い", "12/20", "5名(+2)", "1億円と2億円", "3年2か月"] { assert!(amount(value).is_none(), "{value}"); }
        assert!(amounts(["120", "", "-", "98"].into_iter()) && !amounts(["-", ""].into_iter()) && !amounts(["120", "未定"].into_iter()));
    }

    #[test]
    fn a_column_of_numbers_has_one_unit() {
        let options = grid(&[&["", "A 人を増やす", "B 市販サービス（推奨）", "C 自社開発"], &["初期費用", "なし", "4,200 万円", "1 億 2,000 万円"], &["年間費用", "6,300 万円", "2,600 万円", "1,500 万円"],
            &["作業時間（見込み）", "減らない", "60 % 減", "65 % 減"], &["欠品率（見込み）", "4 % 前後", "2.1 %", "2.0 %"], &["始めるまで", "3 か月", "9 か月", "24 か月"]], 1136.0, 26.0);
        assert_eq!(options.numbers, [false; 4], "the rows are criteria");
        let teams = grid(&[&["部門", "売上", "件数"], &["営業", "1,200 万円", "320 件"], &["開発", "3.5 億円", "98 件"], &["合計", "4 億 7,000 万円", "418"]], 900.0, 26.0);
        assert_eq!(teams.numbers, [false, true, true]);
        for pair in [["¥980", "1.2万円"], ["$1.2M", "$350k"], ["1 day", "12 days"], ["1.2M", "350k"], ["3％", "+4 %"], ["12% 増", "3% 減"], ["2万5,000人", "800人"]] { assert!(amounts(pair.into_iter()), "{pair:?}"); }
        for pair in [["12 %", "3 pt"], ["2 時間", "30 分"], ["¥980", "$12"], ["60 % 減", "2.1 %"], ["12 ms", "3 s"]] { assert!(!amounts(pair.into_iter()), "{pair:?}"); }

        // A number stays in one piece at the left as well.
        let long = "資料の名前だけでなく、本文に書かれた言葉からも目的の資料を探せるようにする";
        let mixed = grid(&[&["項目", "案", "内容"], &["費用", "1 億 2,000 万円", long], &["期間", "9 か月", long]], 700.0, 20.0);
        let format = TextFormat { font_family: Some("@minor".into()), ..Default::default() };
        assert!(!mixed.numbers[1] && crate::layout::text_height("1 億 2,000 万円", mixed.columns[1] - SIDE * 2.0, 20.0, false, &format, &Theme::default()).unwrap() < 32.0, "{:?}", mixed.columns);
    }

    #[test]
    fn columns_follow_their_content_and_alike_ones_are_equally_wide() {
        let even = grid(&[&["評価の観点", "候補A", "候補B"], &["既存環境との連携", "標準で対応", "追加開発が必要"]], 900.0, 20.0);
        assert_eq!(even.columns.iter().sum::<f64>(), 900.0);
        assert_eq!(even.columns[1], even.columns[2]);
        let mixed = grid(&[&["項目", "件数", "内容"], &["検索", "12件", "資料の名前だけでなく、本文に書かれた言葉からも目的の資料を探せるようにする"]], 700.0, 20.0);
        assert!(mixed.columns[2] > mixed.columns[1] * 3.0, "{:?}", mixed.columns);
        assert_eq!(mixed.broken, 0, "short words and numbers stay in one piece: {:?}", mixed.columns);
        assert_eq!(mixed.columns.iter().sum::<f64>(), 700.0);
        // A long name over a column of numbers takes two lines before the words beside it have no room any more.
        let named = grid(&[&["Region", "Revenue in fiscal 2027", "Revenue in fiscal 2028", "Revenue in fiscal 2029"], &["North and west", "1,200", "1,350", "1,410"], &["South and east", "980", "1,020", "1,100"]], 700.0, 20.0);
        assert!(named.numbers == [false, true, true, true] && named.columns[0] > 150.0 && named.broken == 0, "{:?} {}", named.columns, named.broken);
        // An address is longer than its table is wide. The short words beside it stay whole.
        let address = grid(&[&["環境", "接続先"], &["本番", &"a1b2c3d4e5f6".repeat(12)]], 700.0, 20.0);
        assert!(address.columns[0] >= 60.0, "{:?}", address.columns);
        assert_eq!(address.broken, 0);
        // However wide the table is, amounts beside sentences stay together.
        for width in [900.0, 1088.0, 1152.0] {
            let columns = grid(&[&["部門", "件数", "前年比", "主な理由"], &["営業", "120件", "+12%", "問い合わせ窓口を一本化した"], &["開発", "98件", "-3%", "定期リリースに切り替えた"]], width, 26.0).columns;
            assert!(columns[1] == columns[2] && columns[1] < columns[3] / 2.0, "{width}: {columns:?}");
        }
    }

    #[test]
    fn low_rows_get_their_height_from_what_the_others_have_to_spare() {
        assert_eq!(raised(&[40.0, 40.0, 70.0, 40.0], &[58.0; 4]), Some(vec![52.0, 50.0, 80.0, 50.0]));
        assert_eq!(raised(&[40.0, 40.0, 70.0], &[45.0, 130.0, 45.0]), Some(vec![44.0, 101.0, 75.0]), "a high row gives the most and stays high");
        assert_eq!(raised(&[40.0, 60.0], &[60.0, 40.0]), Some(vec![40.0, 60.0]), "nothing is left over");
        assert_eq!(raised(&[40.0, 40.0], &[58.0, 40.0]), None, "all have room");
        assert_eq!(raised(&[40.0, 70.0], &[50.0, 50.0]), None, "the table is too low for its texts");
    }

    #[test]
    fn a_dense_table_has_columns_of_one_width_and_no_bold_names() {
        let long = "Review the request with the team and the customer before the start of";
        let source: Vec<Vec<String>> = (0..7).map(|_| vec![long.to_owned(); 3]).collect();
        let theme = Theme::default();
        let named = Grid::measure("t", &source, None, 700.0, 18.0, 1.0, true, &theme).unwrap();
        let dense = Grid::dense("t", &source, None, 700.0, 18.0, 1.0, &theme).unwrap();
        assert!(dense.least() <= named.least() && dense.columns.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 1e-9), "{} {}", dense.least(), named.least());
        let table = dense.element("t".into(), [0.0, 0.0, 700.0, dense.least()], &source, &theme).unwrap();
        assert!(crate::layout::first_overflow(std::slice::from_ref(&table), &theme).unwrap().is_none());
        let Element::Table { format, .. } = &table else { panic!() };
        let bold = |row, column| format.cell_style(row, column).text_style.unwrap().bold;
        assert_eq!([bold(0, 0), bold(0, 2), bold(1, 0), bold(6, 0), bold(1, 1)], [Some(true), Some(true), Some(false), Some(false), Some(false)]);
        let marked = Grid::dense("t", &source, Some(1), 700.0, 18.0, 1.0, &theme).unwrap();
        assert!(marked.bold(3, 1) && !marked.bold(3, 0), "the column that the table is about stays bold");
        assert!(Grid::dense("t", &source, None, 60.0, 18.0, 1.0, &theme).is_err(), "it is too narrow");
    }

    #[test]
    fn numbers_stand_at_the_right_and_rows_grow_only_so_far() {
        let source = rows(&[&["部門", "件数"], &["営業", "120"], &["開発", "98"]]);
        let grid = Grid::measure("t", &source, None, 600.0, 26.0, 1.0, false, &Theme::default()).unwrap();
        let element = |height: f64| grid.element("t".into(), [0.0, 0.0, 600.0, height], &source, &Theme::default()).unwrap();
        let Element::Table { height, format, .. } = element(448.0) else { panic!() };
        assert_eq!(height, 216.0, "a row with one line is at most 72 px tall");
        assert_eq!((grid.need().ample, grid.need().most), (180.0, 216.0), "60 px are enough for it");
        let align = |row, column| format.cell_style(row, column).text_format.map(|format| format.alignment);
        assert_eq!([align(0, 0), align(1, 0), align(0, 1), align(2, 1)], [None, None, Some(TextAlign::Right), Some(TextAlign::Right)]);
        assert!(format.cell_style(1, 0).text_style.unwrap().bold == Some(true) && format.cell_style(1, 1).text_style.unwrap().bold == Some(false));
        let Element::Table { height, .. } = element(grid.least()) else { panic!() };
        assert_eq!(height, grid.least());
        assert!(crate::layout::first_overflow(&[element(grid.least())], &Theme::default()).unwrap().is_none());
    }

    /// The text of a cell on the lines that it has there, as a text box.
    fn boxed(table: &Element, row: usize, column: usize, right: Option<f64>) -> Element {
        let Element::Table { rows, font_size, format, .. } = table else { panic!() };
        let (style, width) = (format.cell_style(row, column), format.column_widths.as_ref().unwrap().values[column]);
        let padding = style.padding.unwrap();
        let format = TextFormat { font_family: Some("@minor".into()), padding: Some(crate::model::TextPadding { left: 0.0, right: 0.0, top: 0.0, bottom: 0.0 }), ..Default::default() };
        Element::Text { id: "words".into(), x: 0.0, y: 0.0, width: width - padding.left - right.unwrap_or(padding.right), height: 400.0, text: rows[row][column].clone(), font_size: *font_size, color: "@dk1".into(), bold: style.text_style.unwrap().bold == Some(true), format, visual: Default::default() }
    }

    #[test]
    fn the_lines_of_a_cell_end_where_a_reader_pauses() {
        let theme = Theme::default();
        let source = rows(&[&["観点", "市販サービス", "自社開発"], &["運用の負担", "更新は提供元が行い、社内の作業は少ない", "改修と保守を続ける専任の担当者を置く"], &["機能の拡張", "追加の契約で増やせる", "必要に応じて自由に作れる"], &["年間の費用", "2,600万円", "1,500万円"]]);
        let grid = Grid::measure("t", &source, None, 860.0, 26.0, 1.0, false, &theme).unwrap();
        let table = grid.element("t".into(), [0.0, 0.0, 860.0, 448.0], &source, &theme).unwrap();
        let poor = |right: Option<f64>| (0..4).flat_map(|row| (0..3).map(move |column| (row, column))).map(|(row, column)| crate::composition_rhythm::poor_ends(&boxed(&table, row, column, right), &theme).unwrap()).sum::<usize>();
        assert!(poor(Some(SIDE)) > 0, "on the whole width a line ends inside a word");
        assert_eq!(poor(None), 0);
        let Element::Table { rows: kept, format, .. } = &table else { panic!() };
        assert_eq!(kept, &source, "nothing is written into a cell");
        let right = |row, column| format.cell_style(row, column).padding.unwrap().right;
        assert!(right(1, 2) > SIDE && right(0, 1) == SIDE && right(3, 1) == SIDE, "{} {} {}", right(1, 2), right(0, 1), right(3, 1));
        assert!(crate::layout::first_overflow(std::slice::from_ref(&table), &theme).unwrap().is_none());
    }

    #[test]
    fn rows_without_room_keep_theirs_but_for_the_highest() {
        assert_eq!(cut(&[30.0, 60.0, 30.0], 200.0), [30.0, 60.0, 30.0]);
        assert_eq!(cut(&[30.0, 200.0, 40.0], 150.0), [30.0, 80.0, 40.0]);
        assert_eq!(cut(&[30.0, 200.0, 180.0, 40.0], 170.0), [30.0, 50.0, 50.0, 40.0]);
        assert_eq!(cut(&[30.0, 60.0], 40.0), [20.0, 20.0]);
    }

    #[test]
    fn a_highlighted_column_alone_has_fills_and_bold_text() {
        let source = rows(&[&["観点", "候補A", "候補B"], &["精度", "高い", "高い"], &["費用", "900万円", "1,200万円"]]);
        let marked = Grid::measure("t", &source, Some(2), 900.0, 20.0, 1.0, false, &Theme::default()).unwrap();
        let Element::Table { format, .. } = marked.element("t".into(), [0.0, 0.0, 900.0, 400.0], &source, &Theme::default()).unwrap() else { panic!() };
        let look = |row, column| { let style = format.cell_style(row, column); let text = style.text_style.unwrap(); (style.fill.unwrap_or_else(|| default_fill(row).into()), text.bold.unwrap(), text.color.unwrap_or_default()) };
        let said = |fill: &str, bold: bool, color: &str| (fill.to_owned(), bold, color.to_owned());
        assert_eq!([look(0, 2), look(1, 2), look(2, 2)], [said("@accent1", true, ""), said("@lt2", true, ""), said("@lt2", true, "")], "its header has the look of every header");
        assert_eq!([look(0, 0), look(0, 1)], [said("@lt1", true, "@dk1"), said("@lt1", true, "@dk1")]);
        assert_eq!([look(1, 0), look(2, 0), look(1, 1), look(2, 1)], [said("@lt1", true, ""), said("@lt1", true, ""), said("@lt1", false, ""), said("@lt1", false, "")]);
        assert!(marked.columns.iter().sum::<f64>() == 900.0 && marked.broken == 0);
    }
}
