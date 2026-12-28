use crate::{model::{Bullet, Element, TextAlign, TextFormat, VerticalAlign, validate_rows, valid_color}, rich_text::{plain_text, RichParagraph, RichRun, RunStyle, OPEN, UNSTATED}, Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DimensionUnit { Relative, Absolute }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dimensions { pub unit: DimensionUnit, pub values: Vec<f64> }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeRegion { pub row: usize, pub column: usize, pub row_span: usize, pub col_span: usize }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellPadding { pub left: f64, pub right: f64, pub top: f64, pub bottom: f64 }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellOutline { pub color: String, pub width: f64 }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CellStyle {
    #[serde(skip_serializing_if = "Option::is_none")] pub fill: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub outline: Option<CellOutline>,
    #[serde(skip_serializing_if = "Option::is_none")] pub padding: Option<CellPadding>,
    #[serde(skip_serializing_if = "Option::is_none")] pub vertical: Option<VerticalAlign>,
    #[serde(skip_serializing_if = "Option::is_none")] pub text_style: Option<RunStyle>,
    #[serde(skip_serializing_if = "Option::is_none")] pub text_format: Option<TextFormat>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellFormat { pub row: usize, pub column: usize, pub style: CellStyle }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TableFormat {
    #[serde(skip_serializing_if = "Option::is_none")] pub column_widths: Option<Dimensions>,
    #[serde(skip_serializing_if = "Option::is_none")] pub row_heights: Option<Dimensions>,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub merges: Vec<MergeRegion>,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub cells: Vec<CellFormat>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RunStylePatch {
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub bold: Option<Option<bool>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub italic: Option<Option<bool>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub underline: Option<Option<bool>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub font_size: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub color: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub font_family: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub baseline: Option<Option<i32>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub highlight: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub language: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub alternative_language: Option<Option<String>>,
}

impl RunStylePatch {
    pub fn apply_to(&self, target: &mut RunStyle) {
        macro_rules! patch { ($($field:ident),*) => { $(if let Some(value) = &self.$field { target.$field = value.clone(); })* }; }
        patch!(bold, italic, underline, font_size, color, font_family, baseline, highlight, language, alternative_language);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CellTextFormatPatch {
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub italic: Option<Option<bool>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub underline: Option<Option<bool>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub alignment: Option<Option<TextAlign>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub bullet: Option<Option<Bullet>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub font_family: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub paragraphs: Option<Option<Vec<RichParagraph>>>,
}

impl CellTextFormatPatch {
    pub fn apply_to(&self, target: &mut TextFormat) {
        if let Some(v) = self.italic { target.italic = v.unwrap_or(false); }
        if let Some(v) = self.underline { target.underline = v.unwrap_or(false); }
        if let Some(v) = self.alignment { target.alignment = v.unwrap_or(TextAlign::Left); }
        if let Some(v) = self.bullet { target.bullet = v.unwrap_or(Bullet::None); }
        if let Some(v) = &self.font_family { target.font_family = v.clone(); }
        if let Some(v) = &self.paragraphs { target.paragraphs = v.clone().unwrap_or_default(); }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CellStylePatch {
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub fill: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub outline: Option<Option<CellOutline>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub padding: Option<Option<CellPadding>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub vertical: Option<Option<VerticalAlign>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub text_style: Option<Option<RunStylePatch>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")] pub text_format: Option<Option<CellTextFormatPatch>>,
}

impl CellStylePatch {
    pub fn apply_to(&self, target: &mut CellStyle) {
        if let Some(v) = &self.fill { target.fill = v.clone(); }
        if let Some(v) = &self.outline { target.outline = v.clone(); }
        if let Some(v) = &self.padding { target.padding = v.clone(); }
        if let Some(v) = self.vertical { target.vertical = v; }
        if let Some(v) = &self.text_style {
            match v {
                None => target.text_style = None,
                Some(patch) => {
                    let mut current = target.text_style.clone().unwrap_or_default();
                    patch.apply_to(&mut current);
                    target.text_style = if current == RunStyle::default() { None } else { Some(current) };
                }
            }
        }
        if let Some(v) = &self.text_format {
            match v {
                None => target.text_format = None,
                Some(patch) => {
                    let mut current = target.text_format.clone().unwrap_or_default();
                    patch.apply_to(&mut current);
                    target.text_format = if current == TextFormat::default() { None } else { Some(current) };
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellFormatPatch { pub row: usize, pub column: usize, pub style: CellStylePatch }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TableFormatPatch {
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")]
    pub column_widths: Option<Option<Dimensions>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")]
    pub row_heights: Option<Option<Dimensions>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")]
    pub merges: Option<Vec<MergeRegion>>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "crate::deserialize_present")]
    pub cells: Option<Vec<CellFormatPatch>>,
}

impl TableFormat {
    pub fn is_default(&self) -> bool { self == &Self::default() }

    /// Absolute tracks add up to the frame of their table, so they take the size of a new one. Relative tracks only share it out.
    pub(crate) fn follow_frame(&mut self, width: f64, height: f64) {
        for (tracks, extent) in [(&mut self.column_widths, width), (&mut self.row_heights, height)] {
            if let Some(tracks) = tracks.as_mut().filter(|tracks| !tracks.fills(extent)) {
                let sum: f64 = tracks.values.iter().sum();
                for value in &mut tracks.values { *value = *value * extent / sum; }
            }
        }
    }

    /// Scales the cells of a table with it: their padding follows its frame, their outlines and the sizes of their runs the even factor of its text.
    pub(crate) fn scale_cells(&mut self, horizontal: f64, vertical: f64, uniform: f64) {
        for style in self.cells.iter_mut().map(|cell| &mut cell.style) {
            if let Some(padding) = &mut style.padding { padding.left *= horizontal; padding.right *= horizontal; padding.top *= vertical; padding.bottom *= vertical; }
            if let Some(outline) = &mut style.outline { outline.width = (outline.width * uniform).min(20.0); }
            if let Some(size) = style.text_style.as_mut().and_then(|style| style.font_size.as_mut()) { crate::rich_text::scale_run(size, uniform); }
        }
    }

    /// The texts of cells that have paragraphs of their own.
    pub(crate) fn cell_texts(&mut self) -> impl Iterator<Item = &mut TextFormat> { self.cells.iter_mut().filter_map(|cell| cell.style.text_format.as_mut()) }

    /// The sizes that runs in the cells state.
    pub(crate) fn run_sizes(&mut self) -> impl Iterator<Item = &mut f64> {
        self.cells.iter_mut().map(|cell| &mut cell.style).flat_map(|style| {
            let runs = style.text_format.iter_mut().flat_map(|format| &mut format.paragraphs).flat_map(|paragraph| &mut paragraph.runs).map(|run| &mut run.style);
            style.text_style.iter_mut().chain(runs).filter_map(|style| style.font_size.as_mut())
        })
    }
}

/// Whoever writes only the `rows` of a table into a document and says nothing about its cells means them too. The words tell then which row or column is
/// new or missing: a new one looks like the one beside it, one that goes takes its look along, and other words in a cell get the look of those that were
/// there. An edit that names its rows and columns, as `edit_table` does, is taken at its word and does not come here.
pub(crate) fn follow_rows(before: &crate::model::Deck, deck: &mut crate::model::Deck) {
    fn styled(element: &Element) -> bool {
        match element { Element::Table { format, .. } => !format.is_default(), Element::Group { children, .. } => children.iter().any(styled), _ => false }
    }
    fn follow(element: &mut Element, before: &[&Element]) {
        match element {
            Element::Table { id, rows, format, .. } => {
                let Some(was) = before.iter().find(|old| matches!(old, Element::Table { id: old_id, rows: words, format: had, .. } if old_id == id && words != rows && had == format)) else { return; };
                // Where that cannot be, as with merged cells that would be cut, the checks of the edit say what is wrong.
                if let Ok(Element::Table { format: next, .. }) = with_rows(was, rows) { *format = next; }
            }
            Element::Group { children, .. } => for child in children { follow(child, before); },
            _ => {}
        }
    }
    for slide in &mut deck.slides {
        if !slide.elements.iter().any(styled) { continue; }
        let Some(before) = before.slides.iter().find(|old| old.id == slide.id) else { continue; };
        let before = crate::model::element_list(&before.elements);
        for element in slide.elements.iter_mut().filter(|element| styled(element)) { follow(element, &before); }
    }
}

/// Where lines of a table came or went: there, most of the other cells are what they were. Of several such places it is the last one.
fn gap(old: &[Vec<String>], new: &[Vec<String>]) -> usize {
    let (short, long) = if old.len() < new.len() { (old, new) } else { (new, old) };
    let more = long.len() - short.len();
    let alike = |at: usize| -> usize { short.iter().enumerate().map(|(line, cells)| cells.iter().zip(&long[if line < at { line } else { line + more }]).filter(|(one, other)| one == other).count()).sum() };
    (0..=short.len()).max_by_key(|at| alike(*at)).unwrap_or(0)
}

/// The table with these rows. A line that is new or missing is found by the others where only rows or only columns have come or gone. Otherwise it is the last.
fn with_rows(table: &Element, rows: &[Vec<String>]) -> Result<Element> {
    let Element::Table { rows: old, .. } = table else { return Err(Error::Unsupported("table operation requires a table".into())); };
    let ([down, across], [high, wide]) = ([old.len(), old[0].len()], [rows.len(), rows[0].len()]);
    let mut table = table.clone();
    let at = if across == wide { gap(old, rows) } else { down.min(high) };
    for row in 0..high.saturating_sub(down) { table = insert_row(table, at + row, if across == wide { rows[at + row].clone() } else { vec![String::new(); across] })?; }
    for _ in 0..down.saturating_sub(high) { table = remove_row(table, at)?; }
    let columns = |rows: &[Vec<String>]| -> Vec<Vec<String>> { (0..rows[0].len()).map(|column| rows.iter().map(|row| row[column].clone()).collect()).collect() };
    let at = if down == high { gap(&columns(old), &columns(rows)) } else { across.min(wide) };
    for column in 0..wide.saturating_sub(across) { table = insert_column(table, at + column, rows.iter().map(|row| row[at + column].clone()).collect())?; }
    for _ in 0..across.saturating_sub(wide) { table = remove_column(table, at)?; }
    for (row, cells) in rows.iter().enumerate() {
        for (column, text) in cells.iter().enumerate() {
            if matches!(&table, Element::Table { rows, .. } if rows[row][column] != *text) { table = replace_cell_text(table, row, column, text.clone())?; }
        }
    }
    Ok(table)
}

/// Whoever gives a table another frame and says nothing about its absolute tracks, as somebody does who drags it, means them too.
pub(crate) fn follow_frames(before: &crate::model::Deck, deck: &mut crate::model::Deck) {
    fn torn(element: &Element) -> bool {
        match element {
            Element::Table { width, height, format, .. } => [(&format.column_widths, width), (&format.row_heights, height)].into_iter().any(|(tracks, extent)| tracks.as_ref().is_some_and(|tracks| !tracks.fills(*extent))),
            Element::Group { children, .. } => children.iter().any(torn),
            _ => false,
        }
    }
    fn follow(element: &mut Element, before: &[&Element]) {
        match element {
            Element::Table { id, width, height, format, .. } => {
                let same = before.iter().any(|old| matches!(old, Element::Table { id: old_id, format: old, .. } if old_id == id && old.column_widths == format.column_widths && old.row_heights == format.row_heights));
                if same { format.follow_frame(*width, *height); }
            }
            Element::Group { children, .. } => for child in children { follow(child, before); },
            _ => {}
        }
    }
    for slide in &mut deck.slides {
        if !slide.elements.iter().any(torn) { continue; }
        let Some(before) = before.slides.iter().find(|old| old.id == slide.id) else { continue; };
        let before = crate::model::element_list(&before.elements);
        for element in slide.elements.iter_mut().filter(|element| torn(element)) { follow(element, &before); }
    }
}

impl Dimensions {
    /// Whether the tracks fill this extent of their table, which relative ones always do.
    fn fills(&self, extent: f64) -> bool { self.unit == DimensionUnit::Relative || (self.values.iter().sum::<f64>() - extent).abs() <= 0.001 }

    pub fn resolve(&self, count: usize, extent: f64) -> Result<Vec<f64>> {
        if count == 0 || count > 12 || self.values.len() != count || !extent.is_finite() || !(0.01..=4096.0).contains(&extent)
            || self.values.iter().any(|value| !value.is_finite() || !(0.000001..=1_000_000.0).contains(value)) {
            return Err(Error::Invalid("table dimensions require bounded positive values for every track".into()));
        }
        let sum: f64 = self.values.iter().sum();
        if !self.fills(extent) { return Err(Error::Invalid("absolute table dimensions must sum to the frame extent".into())); }
        let values: Vec<_> = self.values.iter().map(|value| value * extent / sum).collect();
        if values.iter().any(|value| *value < 0.01) { return Err(Error::Invalid("table track is smaller than 0.01px".into())); }
        Ok(values)
    }
}

pub(crate) fn tracks(dimensions: Option<&Dimensions>, count: usize, extent: f64) -> Result<Vec<f64>> {
    dimensions.map_or_else(|| Dimensions { unit: DimensionUnit::Relative, values: vec![1.0; count] }.resolve(count, extent), |dimensions| dimensions.resolve(count, extent))
}

impl MergeRegion {
    fn contains(&self, row: usize, column: usize) -> bool {
        row >= self.row && row - self.row < self.row_span && column >= self.column && column - self.column < self.col_span
    }
}

impl TableFormat {
    pub fn validate(&self, rows: &[Vec<String>], width: f64, height: f64) -> Result<()> {
        validate_rows(rows)?;
        if rows.iter().flatten().any(|cell| cell.contains('\r')) { return Err(Error::Invalid("table text uses LF paragraph separators; CR would be normalized by XML".into())); }
        tracks(self.column_widths.as_ref(), rows[0].len(), width)?;
        tracks(self.row_heights.as_ref(), rows.len(), height)?;
        if self.merges.len() > 96 || self.cells.len() > 96 { return Err(Error::Limit("table formatting exceeds 96 cells or merges".into())); }
        let mut occupied = std::collections::BTreeSet::new();
        for (index, region) in self.merges.iter().enumerate() {
            if region.row_span == 0 || region.col_span == 0 || (region.row_span == 1 && region.col_span == 1)
                || region.row.checked_add(region.row_span).is_none_or(|end| end > rows.len())
                || region.column.checked_add(region.col_span).is_none_or(|end| end > rows[0].len()) {
                return Err(Error::Invalid(format!("merged table region is outside the grid or has no span: merges[{index}] starts at row {}, column {} and spans {} rows and {} columns of a table of {} rows and {} columns (rows and columns count from 0)", region.row, region.column, region.row_span, region.col_span, rows.len(), rows[0].len())));
            }
            for row in region.row..region.row + region.row_span {
                for column in region.column..region.column + region.col_span {
                    if !occupied.insert((row,column)) { return Err(Error::Invalid(format!("table merges must be disjoint: merges[{index}] covers rows[{row}][{column}], which another merge covers too"))); }
                    if (row,column) != (region.row,region.column) && !rows[row][column].is_empty() {
                        let text: String = rows[row][column].replace('\n', " ").chars().take(40).collect();
                        return Err(Error::Invalid(format!("merged subordinate cells must be empty; contents are never silently discarded: rows[{row}][{column}] holds \"{text}\" and merges[{index}] covers it. Clear that cell, or move its text to rows[{}][{}], where the merge starts", region.row, region.column)));
                    }
                }
            }
        }
        let mut cells = std::collections::BTreeSet::new();
        for (index, cell) in self.cells.iter().enumerate() {
            if cell.row >= rows.len() || cell.column >= rows[0].len() || !cells.insert((cell.row,cell.column)) { return Err(Error::Invalid(format!("cell style index outside grid or duplicated: cells[{index}] is for row {}, column {} of a table of {} rows and {} columns (rows and columns count from 0)", cell.row, cell.column, rows.len(), rows[0].len()))); }
            let style = &cell.style;
            if let Some(fill) = &style.fill { if fill != "none" { valid_color(fill)?; } }
            if let Some(outline) = &style.outline {
                valid_color(&outline.color)?;
                if !outline.width.is_finite() || !(0.0..=20.0).contains(&outline.width) { return Err(Error::Invalid("table outline width must be 0..20px".into())); }
            }
            if let Some(padding) = &style.padding {
                if [padding.left,padding.right,padding.top,padding.bottom].iter().any(|value| !value.is_finite() || !(0.0..=4096.0).contains(value)) { return Err(Error::Invalid("table padding must be finite in 0..4096px".into())); }
            }
            if let Some(run) = &style.text_style { run.validate()?; }
            if let Some(format) = &style.text_format {
                if format.padding.is_some() { return Err(Error::Unsupported("table text padding uses cell style.padding, not text_format.padding".into())); }
                if format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).any(|run| run.field.is_some()) { return Err(Error::Unsupported("dynamic fields in table cells are not supported".into())); }
                if format.hyperlink.is_some() || format.placeholder.is_some() || format.inherit_layout || format.autofit.is_some() || format.vertical != VerticalAlign::Top { return Err(Error::Unsupported("table text does not support links, placeholders, inheritance, autofit or body vertical alignment; use cell vertical".into())); }
                RunStyle { font_family: format.font_family.clone(), ..Default::default() }.validate()?;
                crate::rich_text::validate_paragraphs(&format.paragraphs)?;
                crate::rich_text::validate_unbroken(&format.paragraphs, "table cells")?;
                if !format.paragraphs.is_empty() && crate::rich_text::plain_text(&format.paragraphs) != rows[cell.row][cell.column] { return Err(Error::Invalid("cell text must equal joined rich paragraph runs".into())); }
            }
        }
        Ok(())
    }

    pub fn cell_style(&self, row: usize, column: usize) -> CellStyle {
        self.cells.iter().find(|cell| cell.row == row && cell.column == column).map(|cell| cell.style.clone()).unwrap_or_default()
    }

    /// Gives a cell this look and no other. The cells stay in their order.
    fn set_cell(&mut self, row: usize, column: usize, style: CellStyle) {
        self.cells.retain(|cell| (cell.row, cell.column) != (row, column));
        if style != CellStyle::default() { self.cells.push(CellFormat { row, column, style }); }
        self.cells.sort_by_key(|cell| (cell.row, cell.column));
    }

    /// `CellStyle::following` for all cells of a table whose format was replaced. `before` are those that it had.
    fn follow_lines(&mut self, before: &[CellFormat], rows: &[Vec<String>]) {
        for cell in before.iter().filter(|cell| cell.style.is_single()) {
            let style = self.cell_style(cell.row, cell.column).following(&cell.style, &rows[cell.row][cell.column]);
            self.set_cell(cell.row, cell.column, style);
        }
    }

    pub(crate) fn merge_at(&self, row: usize, column: usize) -> Option<&MergeRegion> { self.merges.iter().find(|region| region.contains(row,column)) }
}

pub fn validate_element(element: &Element) -> Result<()> {
    let Element::Table { rows, width, height, font_size, format, .. } = element else { return Err(Error::Unsupported("table operation requires a table".into())); };
    if !font_size.is_finite() || !(8.0..=120.0).contains(font_size) { return Err(Error::Invalid("table font size must be 8..120px".into())); }
    format.validate(rows,*width,*height)
}

pub fn update_format(mut element: Element, update: TableFormatPatch) -> Result<Element> {
    validate_element(&element)?;
    if let Element::Table { format, rows, .. } = &mut element {
        if let Some(value) = update.column_widths { format.column_widths = value; }
        if let Some(value) = update.row_heights { format.row_heights = value; }
        if let Some(value) = update.merges { format.merges = value; }
        if let Some(entries) = update.cells {
            if entries.is_empty() {
                let before = std::mem::take(&mut format.cells);
                format.follow_lines(&before, rows);
            } else {
                let mut seen = std::collections::BTreeSet::new();
                for entry in entries {
                    if entry.row >= rows.len() || entry.column >= rows[0].len() || !seen.insert((entry.row, entry.column)) {
                        return Err(Error::Invalid("cell style index outside grid or duplicated".into()));
                    }
                    let before = format.cell_style(entry.row, entry.column);
                    let mut merged = before.clone();
                    entry.style.apply_to(&mut merged);
                    format.set_cell(entry.row, entry.column, merged.following(&before, &rows[entry.row][entry.column]));
                }
            }
        }
    }
    validate_element(&element)?; Ok(element)
}

pub fn replace_format(mut element: Element, replacement: TableFormat) -> Result<Element> {
    validate_element(&element)?;
    let Element::Table { format, .. } = &mut element else { unreachable!() };
    let before = std::mem::replace(format, replacement);
    validate_element(&element)?;
    if let Element::Table { format, rows, .. } = &mut element { format.follow_lines(&before.cells, rows); }
    validate_element(&element)?; Ok(element)
}

pub fn patch_cell_style(mut element: Element, row: usize, column: usize, patch: CellStylePatch) -> Result<Element> {
    validate_element(&element)?;
    if let Element::Table { format, rows, .. } = &mut element {
        if row >= rows.len() || column >= rows[0].len() { return Err(Error::Invalid("cell index outside grid".into())); }
        let before = format.cell_style(row, column);
        let mut merged = before.clone();
        patch.apply_to(&mut merged);
        format.set_cell(row, column, merged.following(&before, &rows[row][column]));
    }
    validate_element(&element)?; Ok(element)
}

pub fn replace_cell_style(element: Element, row: usize, column: usize, style: CellStyle) -> Result<Element> {
    set_cell_style(element, row, column, style)
}

pub(crate) fn cleared_cell_style_fields(before: &CellStyle, after: &CellStyle) -> Vec<&'static str> {
    let mut cleared = Vec::new();
    if before.fill.is_some() && after.fill.is_none() { cleared.push("fill"); }
    if before.outline.is_some() && after.outline.is_none() { cleared.push("outline"); }
    if before.padding.is_some() && after.padding.is_none() { cleared.push("padding"); }
    if before.vertical.is_some() && after.vertical.is_none() { cleared.push("vertical"); }
    if let Some(old_ts) = &before.text_style {
        match &after.text_style {
            None => cleared.push("text_style"),
            Some(new_ts) => {
                macro_rules! chk { ($field:ident, $label:literal) => { if old_ts.$field.is_some() && new_ts.$field.is_none() { cleared.push($label); } }; }
                chk!(bold, "text_style.bold");
                chk!(italic, "text_style.italic");
                chk!(underline, "text_style.underline");
                chk!(font_size, "text_style.font_size");
                chk!(color, "text_style.color");
                chk!(font_family, "text_style.font_family");
                chk!(baseline, "text_style.baseline");
                chk!(highlight, "text_style.highlight");
                chk!(language, "text_style.language");
                chk!(alternative_language, "text_style.alternative_language");
            }
        }
    }
    if let Some(old_tf) = &before.text_format {
        match &after.text_format {
            None => cleared.push("text_format"),
            Some(new_tf) => {
                if old_tf.italic && !new_tf.italic { cleared.push("text_format.italic"); }
                if old_tf.underline && !new_tf.underline { cleared.push("text_format.underline"); }
                if old_tf.alignment != TextAlign::Left && new_tf.alignment == TextAlign::Left { cleared.push("text_format.alignment"); }
                if old_tf.bullet != Bullet::None && new_tf.bullet == Bullet::None { cleared.push("text_format.bullet"); }
                if old_tf.font_family.is_some() && new_tf.font_family.is_none() { cleared.push("text_format.font_family"); }
                if !old_tf.paragraphs.is_empty() && new_tf.paragraphs.is_empty() { cleared.push("text_format.paragraphs"); }
            }
        }
    }
    cleared
}

pub fn replace_cell_text(mut element: Element, row: usize, column: usize, replacement: String) -> Result<Element> {
    validate_element(&element)?;
    crate::model::valid_text(&replacement, 200)?;
    let Element::Table { rows, format, font_size, .. } = &mut element else { unreachable!() };
    let text = rows.get_mut(row).and_then(|cells| cells.get_mut(column)).ok_or_else(|| Error::Invalid("cell index outside grid".into()))?;
    if *text == replacement { return Ok(element); }
    let rich = format.cells.iter_mut().find(|cell| (cell.row, cell.column) == (row, column))
        .and_then(|cell| cell.style.text_format.as_mut());
    if let Some(rich) = rich.filter(|rich| !rich.paragraphs.is_empty()) {
        let proxy = Element::Text { id: "cell".into(), x: 0.0, y: 0.0, width: 1.0, height: 1.0,
            text: text.clone(), font_size: *font_size, color: "000000".into(), bold: false, format: rich.clone(), visual: None };
        let Element::Text { text: updated_text, format: updated_format, .. } = crate::rich_text::replace_text_content(proxy, replacement)? else { unreachable!() };
        *text = updated_text;
        *rich = updated_format;
    } else { *text = replacement; }
    validate_element(&element)?;
    Ok(element)
}

pub fn set_cell_style(mut element: Element, row: usize, column: usize, style: CellStyle) -> Result<Element> {
    validate_element(&element)?;
    if let Element::Table { format, rows, .. } = &mut element {
        if row >= rows.len() || column >= rows[0].len() { return Err(Error::Invalid("cell index outside grid".into())); }
        let style = style.following(&format.cell_style(row, column), &rows[row][column]);
        format.set_cell(row, column, style);
    }
    validate_element(&element)?; Ok(element)
}

pub fn merge_cells(mut element: Element, region: MergeRegion) -> Result<Element> {
    validate_element(&element)?;
    if let Element::Table { format, .. } = &mut element { format.merges.push(region); format.merges.sort_by_key(|region| (region.row,region.column)); }
    validate_element(&element)?; Ok(element)
}

pub fn split_cell(mut element: Element, row: usize, column: usize) -> Result<Element> {
    validate_element(&element)?;
    if let Element::Table { format, rows, .. } = &mut element {
        if row >= rows.len() || column >= rows[0].len() { return Err(Error::Invalid("cell index outside grid".into())); }
        format.merges.retain(|region| !region.contains(row,column));
    }
    Ok(element)
}

pub fn insert_row(element: Element, index: usize, values: Vec<String>) -> Result<Element> { edit_axis(element,index,Some(values),true) }
pub fn insert_column(element: Element, index: usize, values: Vec<String>) -> Result<Element> { edit_axis(element,index,Some(values),false) }
pub fn remove_row(element: Element, index: usize) -> Result<Element> { edit_axis(element,index,None,true) }
pub fn remove_column(element: Element, index: usize) -> Result<Element> { edit_axis(element,index,None,false) }

fn edit_axis(mut element: Element, index: usize, values: Option<Vec<String>>, vertical: bool) -> Result<Element> {
    validate_element(&element)?;
    let Element::Table { rows, format, width, height, .. } = &mut element else { unreachable!() };
    let count = if vertical { rows.len() } else { rows[0].len() };
    let other = if vertical { rows[0].len() } else { rows.len() };
    let inserting = values.is_some();
    if index > count || (!inserting && (index == count || count == 1)) || (inserting && count == if vertical {12} else {8}) || values.as_ref().is_some_and(|values| values.len() != other) { return Err(Error::Invalid("invalid table axis edit".into())); }
    for region in &mut format.merges {
        let start = if vertical { &mut region.row } else { &mut region.column };
        let span = if vertical { region.row_span } else { region.col_span };
        if (inserting && index > *start && index < *start + span) || (!inserting && index >= *start && index < *start + span) { return Err(Error::Unsupported("axis edit crosses a merge; split the region first".into())); }
        if (inserting && index <= *start) || (!inserting && index < *start) { *start = if inserting {*start + 1} else {*start - 1}; }
    }
    format.cells.retain(|cell| inserting || if vertical {cell.row != index} else {cell.column != index});
    for cell in &mut format.cells {
        let coordinate = if vertical { &mut cell.row } else { &mut cell.column };
        if (inserting && *coordinate >= index) || (!inserting && *coordinate > index) { *coordinate = if inserting {*coordinate + 1} else {*coordinate - 1}; }
    }
    // A new row looks like the one before it and a new column like the one on its left, but not like the row of headings and the column of names,
    // unless it takes their place.
    let beside = if !inserting { None } else { match index { 0 => Some(0), 1 if count == 1 => (!vertical).then_some(0), 1 => Some(1), _ => Some(index - 1) } };
    if let Some(beside) = beside.map(|beside| if beside >= index { beside + 1 } else { beside }) {
        for along in 0..other {
            let at = |line: usize| if vertical { (line, along) } else { (along, line) };
            let (row, column) = at(beside);
            let (row, column) = format.merge_at(row, column).map_or((row, column), |region| (region.row, region.column));
            let style = format.cell_style(row, column).look();
            let (row, column) = at(index);
            if style != CellStyle::default() { format.cells.push(CellFormat { row, column, style }); }
        }
    }
    let dimensions = if vertical { &mut format.row_heights } else { &mut format.column_widths };
    if let Some(dimensions) = dimensions {
        let sum: f64 = dimensions.values.iter().sum();
        if inserting { dimensions.values.insert(index,sum / count as f64); } else { dimensions.values.remove(index); }
        if dimensions.unit == DimensionUnit::Absolute {
            let total: f64 = dimensions.values.iter().sum(); let extent = if vertical {*height} else {*width};
            for value in &mut dimensions.values { *value *= extent / total; }
        }
    }
    match (vertical, values) {
        (true,Some(values)) => rows.insert(index,values),
        (true,None) => { rows.remove(index); },
        (false,Some(values)) => for (row,value) in rows.iter_mut().zip(values) { row.insert(index,value); },
        (false,None) => for row in rows { row.remove(index); },
    }
    validate_element(&element)?; Ok(element)
}

pub(crate) fn default_fill(row: usize) -> &'static str { if row == 0 {"@accent1"} else if row % 2 == 0 {"@lt2"} else {"@lt1"} }
pub(crate) fn default_color(row: usize) -> &'static str { if row == 0 {"@lt1"} else {"@dk1"} }

pub(crate) fn effective_default_color(row: usize, fill: Option<&str>, theme: Option<&crate::design::Theme>) -> &'static str {
    let base = default_color(row);
    let Some(fill) = fill.filter(|value| *value != "none") else { return base; };
    let ratio = |token: &str| crate::design::contrast(token, fill, theme);
    if ratio(base).is_some_and(|value| value >= 4.5) { return base; }
    match (ratio("@dk1"), ratio("@lt1")) {
        (Some(dk), Some(lt)) => if dk > lt { "@dk1" } else if lt > dk { "@lt1" } else { base },
        (Some(_), None) => "@dk1",
        (None, Some(_)) => "@lt1",
        (None, None) => base,
    }
}

/// The words of a cell with their look as a text element, for the writer of texts that stay as the file has them (`native_text`).
pub(crate) fn cell_text(rows: &[Vec<String>], size: f64, format: &TableFormat, [row, column]: [usize; 2], theme: &crate::design::Theme) -> Element {
    let (style, text) = (format.cell_style(row, column), rows[row][column].clone());
    let color = effective_default_color(row, style.fill.as_deref(), Some(theme)).into();
    Element::Text { id: String::new(), x: 0.0, y: 0.0, width: 1.0, height: 1.0, format: style.text(&text), text, font_size: size, color, bold: row == 0, visual: None }
}

/// The paragraphs of a cell with these words that say no more than that its lines are single ones, as PowerPoint sets those of a cell without a line spacing.
fn single_lines(text: &str) -> Vec<RichParagraph> {
    text.split('\n').map(|line| RichParagraph { runs: vec![RichRun { text: line.into(), ..Default::default() }], line_spacing: Some(UNSTATED), ..Default::default() }).collect()
}

impl CellStyle {
    /// Whether the paragraphs of the cell are `single_lines`.
    pub(crate) fn is_single(&self) -> bool {
        self.text_format.as_ref().is_some_and(|format| !format.paragraphs.is_empty() && format.paragraphs == single_lines(&plain_text(&format.paragraphs)))
    }

    /// The look of the cell without `single_lines`, for whoever compares looks: they have the words of the cell in them.
    pub(crate) fn without_single_lines(mut self) -> Self {
        if self.is_single() {
            if let Some(format) = &mut self.text_format { format.paragraphs.clear(); }
            self.text_format = self.text_format.filter(|format| !format.is_default());
        }
        self
    }

    /// This look for the cell with these words that had the look `before`: where its lines were single ones and it gets no paragraphs, they still are.
    pub(crate) fn following(mut self, before: &Self, text: &str) -> Self {
        if before.is_single() && self.text_format.as_ref().is_none_or(|format| format.paragraphs.is_empty()) { self.text_format.get_or_insert_with(Default::default).paragraphs = single_lines(text); }
        self
    }

    /// What another cell may take from this one: the look, without the words and without what belongs to single words.
    fn look(mut self) -> Self {
        if let Some(format) = &mut self.text_format {
            if let Some(first) = std::mem::take(&mut format.paragraphs).into_iter().next() {
                format.alignment = first.alignment.unwrap_or(format.alignment);
                if let Some(run) = first.runs.into_iter().next() { self.text_style.get_or_insert_with(Default::default).overlay(&run.style); }
            }
            format.hyperlink = None;
        }
        if let Some(style) = &mut self.text_style { (style.baseline, style.highlight, style.language, style.alternative_language) = (None, None, None, None); }
        self.text_format = self.text_format.filter(|format| !format.is_default());
        self.text_style = self.text_style.filter(|style| *style != Default::default());
        self
    }

    pub(crate) fn text(&self, text: &str) -> TextFormat {
        let mut format = self.text_format.clone().unwrap_or_default();
        if let Some(style) = &self.text_style {
            if format.paragraphs.is_empty() {
                format.paragraphs = text.split('\n').map(|line| crate::rich_text::RichParagraph { runs: vec![crate::rich_text::RichRun { text:line.into(),style:style.clone(),field:None }], ..Default::default() }).collect();
            } else {
                for paragraph in &mut format.paragraphs { for run in &mut paragraph.runs { let mut combined = style.clone(); combined.overlay(&run.style); run.style = combined; } }
            }
        }
        format
    }
}

pub(crate) fn merge_flags(format: &TableFormat, row: usize, column: usize) -> (usize,usize,bool,bool) {
    format.merge_at(row,column).map_or((1,1,false,false), |region| (if column == region.column {region.col_span} else {1}, if row == region.row {region.row_span} else {1}, column != region.column, row != region.row))
}

fn native_number(node: roxmltree::Node<'_, '_>, name: &str, default: f64) -> Result<f64> {
    let value = node.attribute(name).map(|value| value.parse::<f64>().map_err(|_| Error::Invalid(format!("invalid table {name}")))).transpose()?.unwrap_or(default);
    if !value.is_finite() { return Err(Error::Invalid(format!("non-finite table {name}"))); } Ok(value)
}

fn native_flags(cell: roxmltree::Node<'_, '_>) -> Result<(usize,usize,bool,bool)> {
    let span = |name| cell.attribute(name).unwrap_or("1").parse::<usize>().map_err(|_| Error::Invalid("invalid table span".into()));
    let flag = |name| match cell.attribute(name).unwrap_or("0") { "0" | "false" => Ok(false), "1" | "true" => Ok(true), _ => Err(Error::Invalid("invalid table merge flag".into())) };
    Ok((span("gridSpan")?,span("rowSpan")?,flag("hMerge")?,flag("vMerge")?))
}

fn native_fill(node: roxmltree::Node<'_, '_>) -> Option<String> {
    use crate::native::{child,A};
    if child(node,A,"noFill").is_some() { return Some("none".into()); }
    if let Some(color) = crate::shape_style::plain(node) { return Some(color); }
    let fill = child(node,A,"solidFill")?;
    if let Some(color) = child(fill,A,"srgbClr").and_then(|node| node.attribute("val")) { return Some(color.into()); }
    child(fill,A,"schemeClr").and_then(|node| node.attribute("val")).map(|value| format!("@{}", crate::design::color_slot(value)))
}

fn style_difference(mut style: RunStyle, base: &RunStyle) -> RunStyle {
    macro_rules! omit { ($($name:ident),*) => { $(if style.$name == base.$name { style.$name = None; })* }; }
    omit!(bold,italic,underline,font_size,color,font_family,baseline,highlight,language,alternative_language); style
}

pub(crate) fn read_native(table: roxmltree::Node<'_, '_>, width: f64, height: f64, _theme: &crate::design::Theme) -> Result<(Vec<Vec<String>>,f64,TableFormat)> {
    use crate::native::{child,A,body_text};
    let native_rows: Vec<_> = table.children().filter(|node| node.has_tag_name((A,"tr"))).collect();
    let grid = child(table,A,"tblGrid").ok_or_else(|| Error::Invalid("native table grid missing".into()))?;
    let columns: Vec<_> = grid.children().filter(|node| node.has_tag_name((A,"gridCol"))).collect();
    if !(1..=12).contains(&native_rows.len()) || !(1..=8).contains(&columns.len()) { return Err(Error::Limit("native table exceeds 12 rows or 8 columns".into())); }
    let mut rows = Vec::new(); let mut cells = Vec::new();
    for row in &native_rows {
        let row_cells: Vec<_> = row.children().filter(|node| node.has_tag_name((A,"tc"))).collect();
        if row_cells.len() != columns.len() { return Err(Error::Invalid("native table must contain the full rectangular grid".into())); }
        rows.push(row_cells.iter().map(|cell| child(*cell,A,"txBody").map(body_text).unwrap_or_default()).collect::<Vec<_>>()); cells.extend(row_cells);
    }
    validate_rows(&rows)?;
    let mut sizes = std::collections::BTreeMap::new();
    for run in table.descendants().filter(|node| node.has_tag_name((A,"rPr"))) {
        let size = native_number(run,"sz",1500.0)?;
        if (600.0..=9000.0).contains(&size) { *sizes.entry(size.round() as u32).or_insert(0) += 1; }
    }
    let size = sizes.into_iter().max_by_key(|(_,count)| *count).map_or(20.0,|(size,_)| size as f64 / 75.0);
    let read_tracks = |nodes: &[roxmltree::Node<'_, '_>], attribute: &str, extent: f64| -> Result<Option<Dimensions>> {
        let values = nodes.iter().map(|node| native_number(*node,attribute,0.0).map(|value| value / 9525.0)).collect::<Result<Vec<_>>>()?;
        let unit = if (values.iter().sum::<f64>() - extent).abs() <= 0.001 {DimensionUnit::Absolute} else {DimensionUnit::Relative};
        let dimensions = Dimensions {unit,values}; dimensions.resolve(nodes.len(),extent)?;
        Ok(if unit == DimensionUnit::Absolute && dimensions.values.iter().all(|value| (value - extent / nodes.len() as f64).abs() < 0.001) {None} else {Some(dimensions)})
    };
    let mut format = TableFormat { column_widths:read_tracks(&columns,"w",width)?,row_heights:read_tracks(&native_rows,"h",height)?,..Default::default() };
    for (index,cell) in cells.iter().enumerate() {
        let (col_span,row_span,horizontal,vertical) = native_flags(*cell)?;
        if !horizontal && !vertical && (col_span > 1 || row_span > 1) { format.merges.push(MergeRegion {row:index / columns.len(),column:index % columns.len(),row_span,col_span}); }
    }
    format.validate(&rows,width,height)?;
    for (index,cell) in cells.iter().enumerate() {
        let row = index / columns.len(); let column = index % columns.len();
        if native_flags(*cell)? != merge_flags(&format,row,column) { return Err(Error::Invalid("inconsistent native table merge grid".into())); }
        let mut style = CellStyle::default();
        if let Some(properties) = child(*cell,A,"tcPr") {
            style.fill = native_fill(properties).filter(|fill| fill != default_fill(row));
            let padding = CellPadding {left:native_number(properties,"marL",91440.0)? / 9525.0,right:native_number(properties,"marR",91440.0)? / 9525.0,top:native_number(properties,"marT",45720.0)? / 9525.0,bottom:native_number(properties,"marB",45720.0)? / 9525.0};
            if [padding.left,padding.right,padding.top,padding.bottom].iter().any(|value| (*value - 6.0).abs() > 0.0001) { style.padding = Some(padding); }
            style.vertical = match properties.attribute("anchor").unwrap_or("t") {"t"=>None,"ctr"=>Some(VerticalAlign::Middle),"b"=>Some(VerticalAlign::Bottom),_=>return Err(Error::Unsupported("table vertical alignment".into()))};
            let outlines = ["lnL","lnR","lnT","lnB"].iter().map(|tag| child(properties,A,tag).map(|line| -> Result<_> { Ok(CellOutline {color:native_fill(line).filter(|color| color != "none").unwrap_or_else(|| "@dk1".into()),width:if child(line,A,"noFill").is_some() {0.0} else {native_number(line,"w",9525.0)? / 9525.0}}) }).transpose()).collect::<Result<Vec<_>>>()?;
            if outlines.iter().all(|outline| outline.is_some() && *outline == outlines[0]) { style.outline = outlines[0].clone(); }
        }
        if let Some(body) = child(*cell,A,"txBody") {
            let base = RunStyle::frame(size, default_color(row), row == 0, &TextFormat::default());
            // A line that says nothing about its distance is a single one. Where no line of the cell does, that alone makes the cell no rich one.
            let unstated = !body.descendants().any(|node| node.has_tag_name((A,"lnSpc")));
            let lines = || Some(TextFormat { paragraphs:single_lines(&rows[row][column]),..Default::default() }).filter(|format| crate::rich_text::validate_paragraphs(&format.paragraphs).is_ok());
            if let Ok(mut paragraphs) = crate::native::read_rich_paragraphs(body,&base,&TextFormat::default()) {
                for paragraph in &mut paragraphs {
                    if paragraph.alignment == Some(crate::model::TextAlign::Left) { paragraph.alignment = None; }
                    if paragraph.bullet == Some(crate::model::Bullet::None) { paragraph.bullet = None; }
                    paragraph.line_spacing = Some(paragraph.line_spacing.unwrap_or(UNSTATED)).filter(|spacing| *spacing != OPEN);
                    for run in &mut paragraph.runs { run.style = style_difference(run.style.clone(),&base); }
                }
                let simple = paragraphs.iter().all(|paragraph| paragraph.runs.len() == 1 && {
                    let mut properties = paragraph.clone(); properties.runs.clear(); if unstated { properties.line_spacing = None; } properties == crate::rich_text::RichParagraph::default()
                });
                let first = paragraphs.first().and_then(|paragraph| paragraph.runs.first()).map(|run| run.style.clone()).unwrap_or_default();
                if simple && paragraphs.iter().all(|paragraph| paragraph.runs[0].style == first) {
                    if first != RunStyle::default() { style.text_style = Some(first); }
                    if unstated { style.text_format = lines(); }
                } else if !paragraphs.is_empty() { style.text_format = Some(TextFormat { paragraphs,..Default::default() }); }
            } else if unstated { style.text_format = lines(); }
        }
        if style != CellStyle::default() { format.cells.push(CellFormat {row,column,style}); }
    }
    format.validate(&rows,width,height)?;
    Ok((rows,size,format))
}

fn native_fragment(xml: &str, node: roxmltree::Node<'_, '_>) -> Result<String> {
    let mut value = xml[node.range()].to_owned();
    let mut reader = quick_xml::Reader::from_str(&value);
    let event = reader.read_event().map_err(|_| Error::Invalid("table text fragment".into()))?;
    let start = match event {quick_xml::events::Event::Start(start) | quick_xml::events::Event::Empty(start)=>start,_=>return Err(Error::Invalid("table text start element missing".into()))};
    let position = 1 + start.name().as_ref().len();
    let attributes = start.attributes().map(|attribute| attribute.map(|attribute| attribute.key.as_ref().to_vec()).map_err(|_| Error::Invalid("table text namespace attributes".into()))).collect::<Result<Vec<_>>>()?;
    let mut declarations = String::new();
    for namespace in node.namespaces() {
        if namespace.name() == Some("xml") { continue; }
        let name = namespace.name().map_or_else(|| "xmlns".into(),|prefix| format!("xmlns:{prefix}"));
        if !attributes.iter().any(|attribute| attribute == name.as_bytes()) { declarations.push_str(&format!(" {name}=\"{}\"",quick_xml::escape::escape(namespace.uri()))); }
    }
    value.insert_str(position,&declarations); Ok(value)
}

pub(crate) fn patch_paragraphs(xml: &str, body: roxmltree::Node<'_, '_>, generated: &str, next_body: roxmltree::Node<'_, '_>, edits: &mut Vec<(std::ops::Range<usize>,String)>) -> Result<()> {
    use crate::native::{child,A};
    crate::native::read_rich_paragraphs(body,&RunStyle::default(),&TextFormat::default())?;
    let original: Vec<_> = body.children().filter(|node| node.has_tag_name((A,"p"))).collect();
    let next: Vec<_> = next_body.children().filter(|node| node.has_tag_name((A,"p"))).collect();
    for (index,paragraph) in original.iter().enumerate() {
        let replacement = if let Some(next) = next.get(index) {
            let mut replacement = native_fragment(generated,*next)?;
            if let Some(end) = child(*paragraph,A,"endParaRPr") {
                let parsed = crate::pptx::parse(&replacement)?;
                let range = child(parsed.root_element(),A,"endParaRPr").map(|node| node.range());
                if let Some(range) = range { replacement.replace_range(range,&native_fragment(xml,end)?); }
            }
            crate::native_save::without_spacing(replacement,*paragraph,UNSTATED)?
        } else { String::new() };
        edits.push((paragraph.range(),replacement));
    }
    if next.len() > original.len() {
        let added = next[original.len()..].iter().map(|node| {
            let added = native_fragment(generated,*node)?;
            match original.last() { Some(last) => crate::native_save::without_spacing(added,*last,UNSTATED), None => Ok(added) }
        }).collect::<Result<Vec<_>>>()?.concat();
        crate::native_save::insert_child(xml,body,&added,None,edits)?;
    }
    Ok(())
}