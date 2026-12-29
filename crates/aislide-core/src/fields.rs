use crate::{Error, Result, model::valid_text};
use serde::{Deserialize, Serialize};

pub(crate) const SLIDE_TOTAL: &str = "aislide_slidetotal";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub id: String,
    pub kind: String,
}

impl Field {
    pub fn validate(&self) -> Result<()> {
        parse_id(&self.id)?;
        valid_text(&self.kind, 128)?;
        if self.kind.is_empty() || self.kind.chars().any(char::is_control) { return Err(Error::Invalid("empty field type or control character".into())); }
        Ok(())
    }

    pub fn cached_text(&self, slide_number: usize, reference_date: &str) -> Result<Option<String>> {
        self.cached_text_with_options(slide_number, reference_date, None, "en-US")
    }

    pub fn cached_text_with_options(&self, slide_number: usize, reference_date: &str, reference_time: Option<&str>, locale: &str) -> Result<Option<String>> {
        self.validate()?;
        let (year, month, day) = parse_date(reference_date)?;
        let time = reference_time.map(parse_time).transpose()?;
        if self.kind == "slidenum" { return Ok(Some(slide_number.to_string())); }
        if locale != "en-US" { return Ok(None); }
        let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        let month_name = months[month as usize - 1];
        let short = &month_name[..3];
        let short_year = year % 100;
        let date = format!("{month}/{day}/{year}");
        let adjusted_year = year - u32::from(month < 3);
        let offset = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][month as usize - 1];
        let weekday = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][((adjusted_year + adjusted_year / 4 - adjusted_year / 100 + adjusted_year / 400 + offset + day) % 7) as usize];
        let with_time = |seconds: bool, clock24: bool| time.map(|(hour, minute, second)| {
            let display_hour = if clock24 { hour } else if hour % 12 == 0 { 12 } else { hour % 12 };
            let mut value = if clock24 { format!("{display_hour:02}:{minute:02}") } else { format!("{display_hour}:{minute:02}") };
            if seconds { value.push_str(&format!(":{second:02}")); }
            if !clock24 { value.push_str(if hour < 12 { " AM" } else { " PM" }); }
            value
        });
        Ok(match self.kind.as_str() {
            "datetime1" => Some(date.clone()),
            "datetime2" => Some(format!("{weekday}, {month_name} {day}, {year}")),
            "datetime3" => Some(format!("{day} {month_name} {year}")),
            "datetime4" => Some(format!("{month_name} {day}, {year}")),
            "datetime5" => Some(format!("{day:02}-{short}-{short_year:02}")),
            "datetime6" => Some(format!("{month_name} {short_year:02}")),
            "datetime7" => Some(format!("{short}-{short_year:02}")),
            "datetime8" => with_time(false, false).map(|time| format!("{date} {time}")),
            "datetime9" => with_time(true, false).map(|time| format!("{date} {time}")),
            "datetime10" => with_time(false, true),
            "datetime11" => with_time(true, true),
            "datetime12" => with_time(false, false),
            "datetime13" => with_time(true, false),
            _ => None,
        })
    }
}

fn parse_time(value: &str) -> Result<(u32, u32, u32)> {
    let invalid = || Error::Invalid("reference time must be HH:mm:ss in 00:00:00..23:59:59".into());
    let bytes = value.as_bytes();
    if bytes.len() != 8 || bytes[2] != b':' || bytes[5] != b':' || bytes.iter().enumerate().any(|(index, byte)| index != 2 && index != 5 && !byte.is_ascii_digit()) { return Err(invalid()); }
    let hour = value[..2].parse().map_err(|_| invalid())?;
    let minute = value[3..5].parse().map_err(|_| invalid())?;
    let second = value[6..].parse().map_err(|_| invalid())?;
    if hour > 23 || minute > 59 || second > 59 { return Err(invalid()); }
    Ok((hour, minute, second))
}

pub(crate) fn supported_kind(kind: &str) -> bool {
    kind == "slidenum" || kind == SLIDE_TOTAL || matches!(kind, "datetime1" | "datetime2" | "datetime3" | "datetime4" | "datetime5" | "datetime6" | "datetime7" | "datetime8" | "datetime9" | "datetime10" | "datetime11" | "datetime12" | "datetime13")
}

pub fn parse_id(value: &str) -> Result<[u8; 16]> {
    let value = if value.starts_with('{') && value.ends_with('}') { &value[1..value.len() - 1] } else { value };
    if value.len() != 36 || [8, 13, 18, 23].iter().any(|index| value.as_bytes()[*index] != b'-') { return Err(Error::Invalid("field ID must be a UUID".into())); }
    let digits: Vec<_> = value.bytes().enumerate().filter(|(index, _)| ![8, 13, 18, 23].contains(index)).map(|(_, byte)| byte).collect();
    let mut result = [0; 16];
    for (index, pair) in digits.chunks_exact(2).enumerate() {
        let high = (pair[0] as char).to_digit(16).ok_or_else(|| Error::Invalid("field UUID contains non-hex digits".into()))?;
        let low = (pair[1] as char).to_digit(16).ok_or_else(|| Error::Invalid("field UUID contains non-hex digits".into()))?;
        result[index] = (high * 16 + low) as u8;
    }
    Ok(result)
}

pub(crate) fn parse_date(value: &str) -> Result<(u32, u32, u32)> {
    let invalid = || Error::Invalid("reference date must be a valid YYYY-MM-DD date".into());
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' || bytes.iter().enumerate().any(|(index, byte)| index != 4 && index != 7 && !byte.is_ascii_digit()) { return Err(invalid()); }
    let year: u32 = value[..4].parse().map_err(|_| invalid())?;
    let month: u32 = value[5..7].parse().map_err(|_| invalid())?;
    let day: u32 = value[8..].parse().map_err(|_| invalid())?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month { 2 => if leap { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, 1 | 3 | 5 | 7 | 8 | 10 | 12 => 31, _ => return Err(invalid()) };
    if year == 0 || day == 0 || day > days { return Err(invalid()); }
    Ok((year, month, day))
}

pub fn has_fields(element: &crate::model::Element) -> bool {
    match element {
        crate::model::Element::Text { format, .. } | crate::model::Element::Shape { format, .. } => format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).any(|run| run.field.is_some()),
        _ => false,
    }
}

pub fn refresh(deck: &crate::model::Deck, reference_date: &str) -> Result<crate::model::Deck> {
    refresh_with_options(deck, reference_date, None, "en-US")
}

pub fn refresh_with_options(deck: &crate::model::Deck, reference_date: &str, reference_time: Option<&str>, locale: &str) -> Result<crate::model::Deck> {
    parse_date(reference_date)?;
    reference_time.map(parse_time).transpose()?;
    valid_text(locale, 64)?;
    crate::model::validate_deck(deck)?;
    fn visit(elements: &mut [crate::model::Element], number: usize, date: &str, time: Option<&str>, locale: &str) -> Result<()> {
        for element in elements {
            match element {
                crate::model::Element::Group { children, .. } => visit(children, number, date, time, locale)?,
                crate::model::Element::Text { text, format, .. } | crate::model::Element::Shape { text, format, .. } => {
                    for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs) {
                        if let Some(field) = &run.field { if let Some(value) = field.cached_text_with_options(number, date, time, locale)? { run.text = value; } }
                    }
                    if !format.paragraphs.is_empty() { *text = crate::rich_text::plain_text(&format.paragraphs); }
                }
                _ => {}
            }
        }
        Ok(())
    }
    let mut next = deck.clone();
    for (index, slide) in next.slides.iter_mut().enumerate() {
        visit(&mut slide.elements, index + 1, reference_date, reference_time, locale)?;
        for run in slide.notes_paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs) {
            if let Some(field) = &run.field { if let Some(value) = field.cached_text_with_options(index + 1, reference_date, reference_time, locale)? { run.text = value; } }
        }
        if !slide.notes_paragraphs.is_empty() { slide.notes = crate::rich_text::plain_text(&slide.notes_paragraphs); }
    }
    refresh_pagination(&mut next, None);
    crate::model::validate_deck(&next)?;
    Ok(next)
}

pub(crate) fn replace_body(mut element: crate::model::Element, replacement: String) -> Result<crate::model::Element> {
    use crate::model::Element;
    let (text, format) = match &mut element { Element::Text { text, format, .. } | Element::Shape { text, format, .. } => (text, format), _ => return Err(Error::Unsupported("field body".into())) };
    if *text == replacement { return Ok(element); }
    let lines: Vec<_> = replacement.split('\n').collect();
    if replacement.contains('\r') || lines.len() != format.paragraphs.len() { return Err(Error::Unsupported("field body edits must retain paragraph boundaries".into())); }
    for (paragraph, line) in format.paragraphs.iter_mut().zip(lines) {
        let old: Vec<_> = paragraph.runs.iter().flat_map(|run| run.text.chars()).collect();
        let new: Vec<_> = line.chars().collect();
        let prefix = old.iter().zip(&new).take_while(|(left, right)| left == right).count();
        let suffix = old[prefix..].iter().rev().zip(new[prefix..].iter().rev()).take_while(|(left, right)| left == right).count();
        if prefix == old.len() && prefix == new.len() { continue; }
        let end = old.len() - suffix;
        let mut offset = 0;
        let mut inserted = false;
        let mut runs = Vec::new();
        for run in &paragraph.runs {
            let chars: Vec<_> = run.text.chars().collect();
            let limit = offset + chars.len();
            if run.field.is_some() && ((prefix < limit && end > offset) || (prefix == end && prefix > offset && prefix < limit) || (chars.is_empty() && prefix <= offset && end >= offset)) { return Err(Error::Unsupported("plain body edits cannot modify or remove dynamic fields; use refresh_fields for display caches, or set_text_style on the authored source for formatting before native export".into())); }
            if !inserted && prefix <= limit {
                let left = prefix.saturating_sub(offset).min(chars.len());
                if left > 0 { let mut kept = run.clone(); kept.text = chars[..left].iter().collect(); runs.push(kept); }
                let added: String = new[prefix..new.len() - suffix].iter().collect();
                if !added.is_empty() { runs.push(crate::rich_text::RichRun { text: added, style: run.style.clone(), field: None }); }
                inserted = true;
                let right = end.saturating_sub(offset).min(chars.len());
                if right < chars.len() { let mut kept = run.clone(); kept.text = chars[right..].iter().collect(); runs.push(kept); }
            } else if !inserted || offset >= end { runs.push(run.clone()); }
            else if limit > end { let mut kept = run.clone(); kept.text = chars[end - offset..].iter().collect(); runs.push(kept); }
            offset = limit;
        }
        paragraph.runs = runs;
    }
    *text = replacement;
    crate::rich_text::validate_element(&element)?;
    Ok(element)
}

pub(crate) fn read_field(node: roxmltree::Node<'_, '_>) -> Result<Option<Field>> {
    if !node.has_tag_name((crate::native::A, "fld")) { return Ok(None); }
    let field = Field { id: node.attribute("id").unwrap_or("").into(), kind: node.attribute("type").unwrap_or("unknown").into() };
    field.validate()?;
    Ok(Some(field))
}

/// A date or a number of the file as the model has it, for a text in which those of `seen` stand before it. One whose ID is none, or is that of another one of
/// its text, is a word for the model. A save leaves it where it is.
pub(crate) fn known(node: roxmltree::Node<'_, '_>, seen: &mut std::collections::BTreeSet<[u8; 16]>) -> Option<Field> {
    read_field(node).ok().flatten().filter(|field| parse_id(&field.id).is_ok_and(|id| seen.insert(id)))
}

fn is_run(node: &roxmltree::Node<'_, '_>) -> bool { node.has_tag_name((crate::native::A, "r")) || node.has_tag_name((crate::native::A, "fld")) }

fn said(node: roxmltree::Node<'_, '_>) -> String { node.children().filter(|node| node.has_tag_name((crate::native::A, "t"))).filter_map(|node| node.text()).collect() }

/// What the file has for each run of a line: nothing for the empty run of an empty line.
fn written_line<'a, 'input>(natives: Vec<roxmltree::Node<'a, 'input>>, line: &crate::rich_text::RichParagraph) -> Result<Vec<Option<roxmltree::Node<'a, 'input>>>> {
    if natives.is_empty() && matches!(line.runs.as_slice(), [run] if run.text.is_empty() && run.field.is_none()) { return Ok(vec![None]); }
    if natives.len() != line.runs.len() { return Err(Error::Conflict("field run count mismatch".into())); }
    Ok(natives.into_iter().map(Some).collect())
}

/// `written_line` for all the runs of a text, in their order. A line behind a line break (`continued`) stands in the paragraph before it in the file.
fn written_runs<'a, 'input>(body: roxmltree::Node<'a, 'input>, paragraphs: &[crate::rich_text::RichParagraph]) -> Result<Vec<Option<roxmltree::Node<'a, 'input>>>> {
    use crate::native::A;
    let mut lines: Vec<(bool, Vec<_>)> = Vec::new();
    for paragraph in body.children().filter(|node| node.has_tag_name((A, "p"))) {
        let mut line = (false, Vec::new());
        for node in paragraph.children() {
            if node.has_tag_name((A, "br")) { lines.push(std::mem::replace(&mut line, (true, Vec::new()))); } else if is_run(&node) { line.1.push(node); }
        }
        lines.push(line);
    }
    if lines.len() != paragraphs.len() || lines.iter().zip(paragraphs).any(|((continued, _), paragraph)| *continued != paragraph.continued) { return Err(Error::Conflict("field paragraph count mismatch".into())); }
    let mut runs = Vec::new();
    for ((_, natives), paragraph) in lines.into_iter().zip(paragraphs) { runs.extend(written_line(natives, paragraph)?); }
    Ok(runs)
}

fn write_cache(xml: &str, field: roxmltree::Node<'_, '_>, value: &str, edits: &mut Vec<(std::ops::Range<usize>, String)>) -> Result<()> {
    use crate::native::A;
    valid_text(value, 4000)?;
    let texts: Vec<_> = field.children().filter(|node| node.has_tag_name((A, "t"))).collect();
    if texts.len() > 1 { return Err(Error::Unsupported("field cache has multiple text nodes".into())); }
    if let Some(text) = texts.first() {
        if text.children().any(|node| !node.is_text()) { return Err(Error::Unsupported("field cache contains non-text content".into())); }
        let current: String = text.children().filter_map(|node| node.text()).collect();
        if current == value { return Ok(()); }
        let escaped = quick_xml::escape::escape(value).into_owned();
        if let (Some(first), Some(last)) = (text.first_child(), text.last_child()) {
            edits.push((first.range().start..last.range().end, escaped));
        } else { crate::native_save::insert_child(xml, *text, &escaped, None, edits)?; }
    } else {
        crate::native_save::insert_child(xml, field, &format!("<a:t xmlns:a=\"{A}\">{}</a:t>", quick_xml::escape::escape(value)), crate::native::child(field, A, "extLst"), edits)?;
    }
    Ok(())
}

pub(crate) fn patch_paragraph_cache(xml: &str, node: roxmltree::Node<'_, '_>, before: &crate::rich_text::RichParagraph, after: &crate::rich_text::RichParagraph, edits: &mut Vec<(std::ops::Range<usize>, String)>) -> Result<bool> {
    let mut normalized = after.clone();
    if before.runs.len() != after.runs.len() { return Ok(false); }
    for (previous, next) in before.runs.iter().zip(&mut normalized.runs) {
        if previous.field.as_ref().is_some_and(|field| supported_kind(&field.kind)) { next.text = previous.text.clone(); }
    }
    if before != &normalized { return Ok(false); }
    let runs = written_line(node.children().filter(is_run).collect(), before)?;
    let mut pending = Vec::new();
    for ((previous, next), native) in before.runs.iter().zip(&after.runs).zip(runs) {
        let Some(native) = native.filter(|_| previous.text != next.text) else { continue };
        if read_field(native)? != previous.field { return Err(Error::Conflict("notes field identity/type changed".into())); }
        if said(native) != previous.text { return Err(Error::Conflict("notes field cache changed".into())); }
        write_cache(xml, native, &next.text, &mut pending)?;
    }
    edits.extend(pending);
    Ok(true)
}

/// Whether nothing but the values of dates and numbers is another one in `new`.
pub(crate) fn values_alone(old: &crate::model::Element, new: &crate::model::Element) -> Result<bool> {
    use crate::model::Element;
    if !has_fields(old) { return Ok(false); }
    crate::rich_text::validate_element(old)?;
    crate::rich_text::validate_element(new)?;
    let (old_size, old_color, old_bold, before) = match old { Element::Text { font_size, color, bold, format, .. } | Element::Shape { font_size, color, bold, format, .. } => (font_size, color, bold, format), _ => return Ok(false) };
    let (size, color, bold, after) = match new { Element::Text { font_size, color, bold, format, .. } | Element::Shape { font_size, color, bold, format, .. } => (font_size, color, bold, format), _ => return Ok(false) };
    let mut normalized = after.clone();
    // The place and the insets are written elsewhere, and so is what a text takes with it that no longer follows its layout.
    normalized.padding = before.padding.clone(); normalized.inherit_layout = before.inherit_layout;
    if before.paragraphs.len() != after.paragraphs.len() { return Ok(false); }
    let mut changed = false;
    for (previous, next) in before.paragraphs.iter().zip(&mut normalized.paragraphs) {
        if previous.runs.len() != next.runs.len() { return Ok(false); }
        for (previous, next) in previous.runs.iter().zip(&mut next.runs) {
            if previous.text != next.text && previous.field.as_ref().is_some_and(|field| supported_kind(&field.kind)) {
                next.text = previous.text.clone();
                changed = true;
            }
        }
    }
    Ok(changed && crate::canonical::bytes(&(old_size, old_color, old_bold, before))? == crate::canonical::bytes(&(size, color, bold, &normalized))?)
}

pub(crate) fn patch_text_cache(xml: &str, node: roxmltree::Node<'_, '_>, old: &crate::model::Element, new: &crate::model::Element,
    edits: &mut Vec<(std::ops::Range<usize>, String)>) -> Result<bool> {
    use crate::{model::Element, native::{A, P, child}};
    if !values_alone(old, new)? { return Ok(false); }
    let (Element::Text { format: before, .. } | Element::Shape { format: before, .. }, Element::Text { format: after, .. } | Element::Shape { format: after, .. }) = (old, new) else { return Ok(false) };
    let body = child(node, P, "txBody").ok_or_else(|| Error::Conflict("field text body missing".into()))?;
    let mut pending = Vec::new();
    let runs = |format: &'_ crate::model::TextFormat| format.paragraphs.iter().flat_map(|paragraph| paragraph.runs.clone()).collect::<Vec<_>>();
    for ((previous, next), native) in runs(before).into_iter().zip(runs(after)).zip(written_runs(body, &before.paragraphs)?) {
        let Some(native) = native else { continue };
        // The model has a word for a date or a number that it does not know, and `values_alone` lets that one be.
        if read_field(native).ok().flatten() != previous.field && (previous.field.is_some() || previous.text != next.text) { return Err(Error::Conflict("native field identity/type changed".into())); }
        if previous.text != next.text {
            let cached: String = native.children().filter(|node| node.has_tag_name((A, "t"))).flat_map(|node| node.children()).filter_map(|node| node.text()).collect();
            if cached != previous.text { return Err(Error::Conflict("native field cache changed".into())); }
            write_cache(xml, native, &next.text, &mut pending)?;
        }
    }
    edits.extend(pending);
    Ok(true)
}

pub(crate) fn write_generated(package: &mut crate::package::Package, deck: &crate::model::Deck) -> Result<()> {
    write_bound(package, deck, &[])?;
    if let Some(design) = &deck.design {
        for (index, master) in design.masters.iter().enumerate() {
            write_part(package, &format!("ppt/slideMasters/slideMaster{}.xml", index + 1), &master.elements, None)?;
        }
        for (index, layout) in design.layouts.iter().enumerate() {
            write_part(package, &format!("ppt/slideLayouts/slideLayout{}.xml", index + 1), &layout.elements, None)?;
        }
    }
    Ok(())
}

pub(crate) fn write_bound(package: &mut crate::package::Package, deck: &crate::model::Deck, bindings: &[crate::native::NativePart]) -> Result<()> {
    for (index, (slide, path)) in deck.slides.iter().zip(crate::pptx::slide_paths(package)?).enumerate() {
        write_part(package, &path, &slide.elements, bindings.get(index))?;
    }
    Ok(())
}

pub(crate) fn write_part(package: &mut crate::package::Package, path: &str, elements: &[crate::model::Element], binding: Option<&crate::native::NativePart>) -> Result<()> {
        if !crate::model::element_list(elements).iter().any(|element| has_fields(element)) { return Ok(()); }
        let xml = package.text(&path)?.to_owned();
        let parsed = crate::pptx::parse(&xml)?;
        let mut edits = Vec::new();
        for element in crate::model::element_list(elements).into_iter().filter(|element| has_fields(element)) {
            let format = match element { crate::model::Element::Text { format, .. } | crate::model::Element::Shape { format, .. } => format, _ => continue };
            let numeric = binding.and_then(|binding| binding.nodes.get(element.bounds().0));
            let shape = parsed.descendants().find(|node| crate::native::is_shape(*node) && crate::native::properties(*node).is_some_and(|props| if let Some(numeric) = numeric { props.attribute("id") == Some(numeric) } else { props.attribute("name") == Some(element.bounds().0) })).ok_or_else(|| Error::Conflict("field shape missing".into()))?;
            let body = crate::native::child(shape, crate::native::P, "txBody").ok_or_else(|| Error::Conflict("field text body missing".into()))?;
            for (run, native) in format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).zip(written_runs(body, &format.paragraphs)?) {
                let Some(native) = native else { continue };
                if let Some(field) = &run.field {
                    if native.has_tag_name((crate::native::A, "fld")) {
                        if read_field(native)?.as_ref() != Some(field) { return Err(Error::Unsupported("native field identity/type cannot be overwritten".into())); }
                        write_cache(&xml, native, &run.text, &mut edits)?;
                        continue;
                    }
                    let content: String = native.children().filter(|node| node.is_element()).map(|node| &xml[node.range()]).collect();
                    edits.push((native.range(), format!("<a:fld xmlns:a=\"{}\" id=\"{}\" type=\"{}\">{content}</a:fld>", crate::native::A, quick_xml::escape::escape(&field.id), quick_xml::escape::escape(&field.kind))));
                }
                // One that is a word for the model (`known`) says the same as that.
                else if native.has_tag_name((crate::native::A, "fld")) && said(native) != run.text { return Err(Error::Unsupported("native field cannot be silently flattened".into())); }
            }
        }
        if !edits.is_empty() { package.replace_part(&path, crate::native_save::apply(xml, edits)?)?; }
    Ok(())
}

pub fn refresh_native(bytes: Vec<u8>, reference_date: &str) -> Result<Vec<u8>> {
    refresh_native_with_options(bytes, reference_date, None, "en-US")
}

pub(crate) fn refresh_native_with_options(bytes: Vec<u8>, reference_date: &str, reference_time: Option<&str>, locale: &str) -> Result<Vec<u8>> {
    parse_date(reference_date)?;
    reference_time.map(parse_time).transpose()?;
    let mut package = crate::package::Package::open(bytes)?;
    crate::review::ensure_unprotected(&package)?;
    crate::native::read(&package)?;
    for (index, path) in crate::pptx::slide_paths(&package)?.iter().enumerate() {
        let xml = package.text(path)?.to_owned(); let parsed = crate::pptx::parse(&xml)?; let mut edits = Vec::new();
        for node in parsed.descendants().filter(|node| node.has_tag_name((crate::native::A, "fld"))) {
            let field = read_field(node)?.ok_or_else(|| Error::Invalid("field missing".into()))?;
            let Some(value) = field.cached_text_with_options(index + 1, reference_date, reference_time, locale)? else { continue };
            write_cache(&xml, node, &value, &mut edits)?;
        }
        if !edits.is_empty() { package.replace_part(path, crate::native_save::apply(xml, edits)?)?; }
    }
    let bytes = package.save()?;
    crate::native::read(&crate::package::Package::open(bytes.clone())?)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_ids_and_reference_dates_are_validated() {
        let field = Field { id: "{00112233-4455-6677-8899-aabbccddeeff}".into(), kind: "slidenum".into() };
        assert_eq!(parse_id(&field.id).unwrap()[15], 255);
        assert_eq!(field.cached_text(7, "2024-02-29").unwrap(), Some("7".into()));
        assert!(field.cached_text(7, "2023-02-29").is_err());
        assert!(parse_id("00112233-4455-6677-8899-aabbccddeefx").is_err());
        let unknown = Field { kind: "vendor-field".into(), ..field };
        assert_eq!(unknown.cached_text(7, "2026-09-17").unwrap(), None);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignField {
    pub master_id: String,
    #[serde(default)] pub layout_id: Option<String>,
    pub kind: DesignFieldKind,
    pub reference_date: String,
    #[serde(default)] pub text: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesignFieldKind { SlideNumber, Date, Footer }

fn instance_id(scope: &str, element: &str, ordinal: usize) -> String {
    use sha2::{Digest, Sha256};
    let bytes = Sha256::digest(format!("aislide-field\0{scope}\0{element}\0{ordinal}"));
    let hex = format!("{bytes:x}");
    format!("{{{}-{}-4{}-8{}-{}}}", &hex[..8], &hex[8..12], &hex[13..16], &hex[17..20], &hex[20..32]).to_ascii_uppercase()
}

pub(crate) fn pagination(element: &mut crate::model::Element, scope: &str, number: usize, total: usize) {
    use crate::{model::Element, rich_text::{RichParagraph, RichRun}};
    if let Element::Text { id, text, format, .. } = element {
        format.paragraphs = vec![RichParagraph { runs: vec![
            RichRun { text: number.to_string(), field: Some(Field { id: instance_id(scope, id, 0), kind: "slidenum".into() }), ..Default::default() },
            RichRun { text: " / ".into(), ..Default::default() },
            RichRun { text: total.to_string(), field: Some(Field { id: instance_id(scope, id, 1), kind: SLIDE_TOTAL.into() }), ..Default::default() },
        ], ..Default::default() }];
        *text = crate::rich_text::plain_text(&format.paragraphs);
    }
}

/// Brings the cached "page / total" texts up to date and, for a slide that moved, a cached slide number that showed its old position.
pub(crate) fn refresh_pagination(deck: &mut crate::model::Deck, previous: Option<&crate::model::Deck>) {
    use crate::model::Element;
    fn visit(elements: &mut [Element], number: usize, total: usize, moved_from: Option<&str>, previous: &std::collections::BTreeMap<&str, &str>) {
        for element in elements {
            match element {
                Element::Group { children, .. } => visit(children, number, total, moved_from, previous),
                Element::Text { text, format, .. } | Element::Shape { text, format, .. }
                    if format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).any(|run| run.field.as_ref().is_some_and(|field| field.kind == SLIDE_TOTAL)) => {
                    for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs) {
                        if let Some(field) = &run.field {
                            // Explicit cache edits, including Undo's inverse patch, retain their exact bytes.
                            if previous.get(field.id.as_str()).is_some_and(|old| *old != run.text) { continue; }
                            if field.kind == "slidenum" { run.text = number.to_string(); }
                            if field.kind == SLIDE_TOTAL { run.text = total.to_string(); }
                        }
                    }
                    *text = crate::rich_text::plain_text(&format.paragraphs);
                }
                Element::Text { text, format, .. } | Element::Shape { text, format, .. } => {
                    let Some(moved_from) = moved_from else { continue; };
                    let mut changed = false;
                    for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs) {
                        // A cache that did not show the old position was written on purpose, and one that this edit set keeps its value.
                        if run.field.as_ref().is_some_and(|field| field.kind == "slidenum" && previous.get(field.id.as_str()) == Some(&moved_from)) && run.text == moved_from {
                            run.text = number.to_string(); changed = true;
                        }
                    }
                    if changed { *text = crate::rich_text::plain_text(&format.paragraphs); }
                }
                _ => {}
            }
        }
    }
    let total = deck.slides.len();
    for (index, slide) in deck.slides.iter_mut().enumerate() {
        let position = previous.and_then(|deck| deck.slides.iter().position(|old| old.id == slide.id));
        let old = previous.zip(position).map(|(deck, position)| &deck.slides[position]);
        let moved_from = position.filter(|position| *position != index).map(|position| (position + 1).to_string());
        let fields: std::collections::BTreeMap<_, _> = old.into_iter().flat_map(|slide| crate::model::element_list(&slide.elements)).flat_map(|element| match element {
            Element::Text { format, .. } | Element::Shape { format, .. } => format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter_map(|run| run.field.as_ref().map(|field| (field.id.as_str(), run.text.as_str()))).collect::<Vec<_>>(),
            _ => Vec::new(),
        }).collect();
        visit(&mut slide.elements, index + 1, total, moved_from.as_deref(), &fields);
    }
}

/// Sets the cached slide numbers of a slide that is new at its position, such as a copy, which carries the number of its source.
pub(crate) fn number_slide(elements: &mut [crate::model::Element], number: usize) {
    use crate::model::Element;
    for element in elements {
        match element {
            Element::Group { children, .. } => number_slide(children, number),
            Element::Text { text, format, .. } | Element::Shape { text, format, .. } => {
                let mut changed = false;
                for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter(|run| run.field.as_ref().is_some_and(|field| field.kind == "slidenum")) { run.text = number.to_string(); changed = true; }
                if changed { *text = crate::rich_text::plain_text(&format.paragraphs); }
            }
            _ => {}
        }
    }
}

/// A paragraph that shows the slide number, for the text of element `id` of a slide, layout or master (the scope).
pub(crate) fn slide_number(scope: &str, id: &str, shown: &str) -> crate::rich_text::RichParagraph {
    crate::rich_text::RichParagraph { runs: vec![crate::rich_text::RichRun { text: shown.into(), field: Some(Field { id: instance_id(scope, id, 0), kind: "slidenum".into() }), ..Default::default() }], ..Default::default() }
}

/// Element IDs of the slide number and the footer that the design presets have. PowerPoint's Header & Footer dialog finds them on the master and
/// the layouts.
pub(crate) const PRESET_NUMBER: &str = "preset-number";
pub(crate) const PRESET_FOOTER: &str = "preset-footer";
/// What a template of a preset shows in place of a slide number until `set_design_field` switches the numbers of the deck on.
pub(crate) const NUMBER_SIGN: &str = "\u{2039}#\u{203a}";

pub(crate) fn from_preset(template: &crate::model::Element) -> bool { matches!(template.bounds().0, PRESET_NUMBER | PRESET_FOOTER) && special(template).is_some() }

/// A number or footer that a preset has ready and nobody switched on for the deck. A slide gets it only when it is composed with one.
fn offered(template: &crate::model::Element) -> bool {
    from_preset(template) && matches!(template, crate::model::Element::Text { text, .. } if text.is_empty() || text == NUMBER_SIGN)
}

/// The slide number or footer placeholder a slide on this layout uses: one that somebody set up themselves before the one of a preset.
pub(crate) fn furniture(elements: &[crate::model::Element], kind: crate::model::PlaceholderKind) -> Option<&crate::model::Element> {
    let of_kind = |element: &&crate::model::Element| special(element).is_some_and(|placeholder| placeholder.kind == kind);
    elements.iter().filter(of_kind).find(|element| !from_preset(element)).or_else(|| elements.iter().find(of_kind))
}

/// Whether assigning a layout leaves this placeholder of it off the slide: an offered footer has no text to show, an offered slide number is
/// added only to a deck whose slides show their numbers, and a preset's date line, section number or attribution is there for those who need it.
pub(crate) fn left_out(layout: &crate::design::SlideLayout, template: &crate::model::Element, numbered: bool) -> bool {
    if offered(template) { return !(numbered && special(template).is_some_and(|placeholder| placeholder.kind == crate::model::PlaceholderKind::SlideNumber)); }
    layout.master_id == "preset-master" && matches!(template, crate::model::Element::Text { format, .. } if format.placeholder.as_ref().is_some_and(|placeholder| crate::preset_stages::optional(&layout.id, placeholder.index)))
}

pub(crate) fn shows_numbers(slide: &crate::model::Slide) -> bool {
    slide.elements.iter().any(|element| special(element).is_some_and(|placeholder| placeholder.kind == crate::model::PlaceholderKind::SlideNumber))
}

/// Whether a text is the number of its slide. Its digits stand in a box of their own that any font fits, so neither a preview nor a layout
/// report warns when they are drawn in another font than the theme names: on many slides that would be the only warning, and nothing to act on.
pub(crate) fn is_slide_number(format: &crate::model::TextFormat) -> bool {
    format.placeholder.as_ref().is_some_and(|placeholder| placeholder.kind == crate::model::PlaceholderKind::SlideNumber)
}

/// A slide number or date of a layout as an element of one slide, with field identities of its own and the number of the slide.
pub(crate) fn instantiate(element: &crate::model::Element, scope: &str, number: usize) -> crate::model::Element {
    let mut result = element.clone();
    if let crate::model::Element::Text { id, text, format, .. } = &mut result {
        for (index, run) in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).enumerate() {
            if let Some(field) = &mut run.field {
                field.id = instance_id(scope, id, index);
                if field.kind == "slidenum" { run.text = number.to_string(); }
            }
        }
        if !format.paragraphs.is_empty() { *text = crate::rich_text::plain_text(&format.paragraphs); }
    }
    result
}

pub(crate) fn special(element: &crate::model::Element) -> Option<&crate::model::Placeholder> {
    use crate::model::{Element, PlaceholderKind};
    match element {
        Element::Text { format, .. } => format.placeholder.as_ref().filter(|placeholder| matches!(placeholder.kind, PlaceholderKind::SlideNumber | PlaceholderKind::Date | PlaceholderKind::Footer)),
        _ => None,
    }
}

/// Whether each slide has a date, a footer or a number of its own choice. The layouts of a file from PowerPoint have all three, and a slide shows
/// those that its author put on it. The layouts of AISlide have what the whole deck shows.
pub(crate) fn chosen(layout: &crate::design::SlideLayout, template: &crate::model::Element) -> bool {
    layout.source_id.is_some() && !from_preset(template) && special(template).is_some()
}

fn has_kind(elements: &[crate::model::Element], kind: crate::model::PlaceholderKind) -> bool { elements.iter().any(|element| special(element).is_some_and(|other| other.kind == kind)) }

/// Which of the date, the footer and the number the slides of a deck show.
pub(crate) fn shown(deck: &crate::model::Deck) -> Vec<crate::model::PlaceholderKind> { ORDER.into_iter().filter(|kind| deck.slides.iter().any(|slide| has_kind(&slide.elements, *kind))).collect() }

/// Whether a slide that is made anew has this date, footer or number of its layout: it is switched on for the deck, or the slides choose for themselves and one of them has it.
pub(crate) fn given(shown: &[crate::model::PlaceholderKind], layout: &crate::design::SlideLayout, template: &crate::model::Element) -> bool {
    !chosen(layout, template) || special(template).is_some_and(|placeholder| shown.contains(&placeholder.kind))
}

/// Takes off a slide without content what it has from its layout, and answers with the date, the footer and the number among that, for `complete`. A new slide has them where
/// they are switched on for the deck or the slide beside it has them, and placeholders without words from PowerPoint, and is an empty one all the same. `Err` names what a slide has
/// of its own, and then it stays as it is. That can also be one of the three, if somebody has moved it or given it another look.
pub(crate) fn emptied(slide: &mut crate::model::Slide, design: Option<&crate::design::Design>) -> std::result::Result<Vec<crate::model::Element>, Vec<String>> {
    use crate::model::Element;
    let layout = design.and_then(|design| design.layout_or_first(slide.layout_id.as_deref()));
    let own = |element: &&Element| {
        let Some(placeholder) = special(element) else { return !matches!(element, Element::Text { text, format, .. } if text.trim().is_empty() && format.placeholder.is_some()); };
        let template = layout.and_then(|layout| layout.elements.iter().find(|template| special(template) == Some(placeholder)));
        !template.is_some_and(|template| follows(element) || Place::of(element) == Place::of(template) && element.visual() == template.visual())
    };
    let content: Vec<_> = slide.elements.iter().filter(own).map(|element| element.bounds().0.to_owned()).collect();
    if !content.is_empty() { return Err(content); }
    let taken = std::mem::take(&mut slide.elements);
    if !taken.is_empty() { crate::review::forget_removed(slide); }
    Ok(taken.into_iter().filter(|element| special(element).is_some()).collect())
}

/// The date, the footer and the number that a new slide starts with: those of the slide before it, or of the next one for the first slide. A
/// slide that has something on it already shows what it is meant to show.
pub(crate) fn beside(slides: &[crate::model::Slide], position: usize) -> Vec<crate::model::Element> {
    if !slides[position].elements.is_empty() { return Vec::new(); }
    let words = |element: &&crate::model::Element| special(element).is_some() && matches!(element, crate::model::Element::Text { text, .. } if !text.trim().is_empty());
    slides.get(position.checked_sub(1).unwrap_or(1)).into_iter().flat_map(|slide| &slide.elements).filter(words).cloned().collect()
}

/// What a new slide takes for a date, a footer or a number of its layout, where the slide beside it shows one. A number that is typed there is
/// that of the other slide, so the new one gets the field of the layout.
pub(crate) fn taken<'a>(beside: &'a [crate::model::Element], template: &'a crate::model::Element) -> Option<&'a crate::model::Element> {
    let kind = special(template)?.kind;
    let found = beside.iter().find(|element| special(element).is_some_and(|other| other.kind == kind))?;
    Some(if kind == crate::model::PlaceholderKind::SlideNumber && !has_fields(found) && has_fields(template) { template } else { found })
}

/// Puts the fields and footers of the masters on their layouts, and those of the layouts on the slides. The layouts of a preset have the
/// ones they need, and a slide gets what a preset offers only after it was switched on for the deck. A slide of a file gets only what is new
/// since `previous`, or what was just switched on for its layout.
pub(crate) fn materialize(deck: &mut crate::model::Deck, previous: Option<&crate::design::Design>, switched_on: Option<(crate::model::PlaceholderKind, &std::collections::BTreeSet<String>)>) -> Result<()> {
    use crate::model::Element;
    let page = (f64::from(deck.width), f64::from(deck.height));
    let Some(design) = &mut deck.design else { return Ok(()); };
    let wanted = |layout: &str, kind| switched_on.is_some_and(|(on, layouts)| on == kind && layouts.contains(layout));
    for layout in &mut design.layouts {
        let master = design.masters.iter().find(|master| master.id == layout.master_id).ok_or_else(|| Error::Invalid("master missing".into()))?;
        for template in master.elements.iter().filter(|element| special(element).is_some() && !from_preset(element)) {
            let placeholder = special(template).unwrap();
            if layout.elements.iter().any(|element| !from_preset(element) && special(element).is_some_and(|other| other.kind == placeholder.kind)) { continue; }
            let old = previous.and_then(|design| design.masters.iter().find(|before| before.id == master.id));
            if chosen(layout, template) && !wanted(&layout.id, placeholder.kind) && old.is_some_and(|old| has_kind(&old.elements, placeholder.kind)) { continue; }
            if layout.elements.iter().any(|element| element.bounds().0 == template.bounds().0 || matches!(element, Element::Text { format, .. } if format.placeholder.as_ref().is_some_and(|other| other.index == placeholder.index))) { return Err(Error::Conflict("master field conflicts with layout content".into())); }
            layout.elements.push(instantiate(template, &format!("layout:{}", layout.id), 1));
        }
    }
    let design = &*design;
    let mut puts = Puts { design, page, known: Default::default() };
    for (index, slide) in deck.slides.iter_mut().enumerate() {
        let mut new = false;
        let layout = design.layout_or_first(slide.layout_id.as_deref()).ok_or_else(|| Error::Invalid("layout missing".into()))?;
        // A footer without words, as after the one of the deck was cleared, would only leave an empty text box.
        slide.elements.retain(|element| !(matches!(element, Element::Text { text, .. } if text.is_empty()) && layout.elements.iter().any(|template| offered(template) && special(template) == special(element))));
        for template in layout.elements.iter().filter(|element| special(element).is_some() && !offered(element)) {
            let placeholder = special(template).unwrap();
            if slide.elements.iter().any(|element| special(element) == Some(placeholder)) { continue; }
            if chosen(layout, template) {
                let old = previous.and_then(|design| design.layouts.iter().find(|before| before.id == layout.id));
                let empty = matches!(template, Element::Text { text, .. } if text.is_empty());
                if empty || has_kind(&slide.elements, placeholder.kind) || !wanted(&layout.id, placeholder.kind) && old.is_some_and(|old| has_kind(&old.elements, placeholder.kind)) { continue; }
            }
            let mut added = instantiate(template, &format!("slide:{}", slide.id), index + 1);
            new = true;
            // A composed slide of a deck without this placeholder brought a number of its own: it takes the place the deck now gives numbers.
            let own = slide.elements.iter().position(|element| placeholder.kind == crate::model::PlaceholderKind::SlideNumber && matches!(element, Element::Text { format, .. } if !format.inherit_layout)
                && special(element).is_some_and(|other| other.kind == placeholder.kind && other.index == crate::preset_stages::NUMBER));
            if let (Some(position), Element::Text { id, format, .. }) = (own, &mut added) {
                *id = slide.elements[position].bounds().0.to_owned(); format.inherit_layout = crate::design::can_be_followed(template);
                slide.elements[position] = added;
                continue;
            }
            put(slide, added, template)?;
        }
        if new { puts.settle(slide, layout); }
    }
    Ok(())
}

/// The date, the footer and the number in the order in which they look for their places on a slide. None of them minds a later one.
const ORDER: [crate::model::PlaceholderKind; 3] = [crate::model::PlaceholderKind::Footer, crate::model::PlaceholderKind::SlideNumber, crate::model::PlaceholderKind::Date];

/// Puts `added`, which was made from a template of its layout, on a slide in front of all that is there.
fn put(slide: &mut crate::model::Slide, mut added: crate::model::Element, template: &crate::model::Element) -> Result<()> {
    if let crate::model::Element::Text { id, format, .. } = &mut added {
        if slide.elements.iter().any(|element| element.bounds().0 == id) {
            *id = (1..=256).map(|number| format!("dynamic-field-{number}")).find(|id| !slide.elements.iter().any(|element| element.bounds().0 == id)).ok_or_else(|| Error::Limit("field element IDs exhausted".into()))?;
        }
        format.inherit_layout = crate::design::can_be_followed(template);
    }
    slide.elements.push(added);
    Ok(())
}

/// Finds the dates, the footers and the numbers of slides their places. To tell whether one still is where it was put on its layout takes a copy of all that is there and on
/// the master, so that is asked once for all slides of a layout.
struct Puts<'a> { design: &'a crate::design::Design, page: (f64, f64), known: std::collections::BTreeMap<(&'a str, &'a str), bool> }

impl<'a> Puts<'a> {
    fn new(design: &'a crate::design::Design, width: u32, height: u32) -> Self { Self { design, page: (f64::from(width), f64::from(height)), known: Default::default() } }

    /// Whether a date, a footer or a number of a layout stands in a row that a design or `place` has made. The author of a file has chosen the places there, and what came into
    /// a row of a file stays in it.
    fn placed(&mut self, layout: &'a crate::design::SlideLayout, template: &'a crate::model::Element) -> bool {
        let (design, page, top) = (self.design, self.page, frame(template)[1]);
        layout.elements.iter().filter(|other| special(other).is_some() && (frame(other)[1] - top).abs() < 0.1).all(|other| from_preset(other) || *self.known.entry((layout.id.as_str(), other.bounds().0))
            .or_insert_with(|| design.master_of(layout).is_some_and(|master| as_put(page, master, Some(layout), other))))
    }

    /// Moves the date, the footer and the number of a slide that follow its layout off the content that stands there, such as a chart that fills the page or a footer that was
    /// composed for other templates. The whole row of them goes down, right below that content, if the page has the room, and a footer begins behind the words of a source line. A
    /// date with its place above the footer goes into the row, or to the end of a line that stands there (`line_end`). What finds no better place stays.
    fn settle(&mut self, slide: &mut crate::model::Slide, layout: &'a crate::design::SlideLayout) {
        use crate::model::{covered, Element, PlaceholderKind::Date};
        let mut fields: Vec<usize> = Vec::new();
        for kind in ORDER {
            for (at, element) in slide.elements.iter().enumerate().filter(|(_, element)| follows(element) && special(element).is_some_and(|own| own.kind == kind)) {
                let template = layout.elements.iter().find(|template| special(template) == special(element));
                if template.is_some_and(|template| self.placed(layout, template)) { fields.push(at); }
            }
        }
        if fields.is_empty() { return; }
        let (theme, page) = (crate::design::master_theme(self.design, &layout.master_id), self.page.1);
        let content: Vec<usize> = (0..slide.elements.len()).filter(|at| !fields.contains(at)).collect();
        let met = |elements: &[Element], at: usize, place: [f64; 4]| content.iter().copied().filter(|other| !spares(&elements[*other], &elements[at], place, theme, page)).collect::<Vec<_>>();
        // Where a field begins in this place: behind the words of a line that stands there.
        let begun = |elements: &[Element], at: usize, place: [f64; 4]| {
            let from = met(elements, at, place).into_iter().filter_map(|line| begin_behind(&elements[line], &elements[at], place, theme, page)).reduce(f64::max);
            from.map_or(place, |from| [from, place[1], place[0] + place[2] - from, place[3]])
        };
        // How far down the content reaches on which the words of a field would lie there.
        let under = |elements: &[Element], at: usize, place: [f64; 4]| {
            met(elements, at, begun(elements, at, place)).into_iter().map(|other| { let [_, top, _, down] = covered(&elements[other]); top + down }).reduce(f64::max)
        };
        let (dates, mut rest): (Vec<usize>, Vec<usize>) = fields.into_iter().partition(|at| special(&slide.elements[*at]).is_some_and(|own| own.kind == Date));
        let mut downs: Vec<[f64; 2]> = Vec::new();
        while let Some(top) = rest.first().map(|at| frame(&slide.elements[*at])[1]) {
            let (row, others): (Vec<usize>, Vec<usize>) = rest.into_iter().partition(|at| (frame(&slide.elements[*at])[1] - top).abs() < 0.1);
            rest = others;
            let reach = row.iter().filter_map(|at| under(&slide.elements, *at, frame(&slide.elements[*at]))).reduce(f64::max).filter(|down| *down > top);
            // The frames can be higher than what is left of the page below the content, though the words have the room there.
            let lowest = page - row.iter().map(|at| frame(&slide.elements[*at])[3]).fold(0.0, f64::max);
            let reach = reach.map(|down| down.min(lowest)).filter(|down| *down > top);
            let free = |down: &f64| row.iter().all(|at| { let [x, _, width, height] = frame(&slide.elements[*at]); under(&slide.elements, *at, [x, *down, width, height]).is_none() });
            let level = reach.filter(free).unwrap_or(top);
            downs.push([top, level - top]);
            for at in row {
                let own = frame(&slide.elements[at]);
                let place = begun(&slide.elements, at, [own[0], own[1] + (level - top), own[2], own[3]]);
                if place != own { move_to(&mut slide.elements[at], place); }
            }
        }
        let Some(at) = dates.into_iter().next() else { return; };
        let (date, own) = (&slide.elements[at], frame(&slide.elements[at]));
        let others: Vec<&Element> = slide.elements.iter().enumerate().filter(|(other, _)| *other != at).map(|(_, element)| element).collect();
        let free = |place: [f64; 4]| others.iter().all(|other| spares(other, date, place, theme, page));
        // Above the footer it has a line of its own, and all of its frame is free there.
        let over = neighbor(&layout.elements, Date, page).map(frame).filter(|foot| own[1] < foot[1]);
        if over.is_some() && others.iter().all(|other| opens(other, own)) { return; }
        let into = over.map_or(own, |[left, top, width, height]| [left, top, own[2].min(width), height]);
        // In the row it goes down with the others.
        let down = downs.into_iter().find(|[top, _]| (top - into[1]).abs() < 0.1).map_or_else(|| under(&slide.elements, at, into).map_or(0.0, |reach| (reach - into[1]).max(0.0)), |[_, down]| down);
        let row = [into[0], into[1] + down, into[2], into[3]];
        if row == own && free(own) { return; }
        let mut moved = date.clone();
        let lowest = [row[0], page - row[3], row[2], row[3]];
        if row[1] <= lowest[1] + 0.01 && free(row) { move_to(&mut moved, row); }
        else if let Some(ended) = line_end(&others, date, [own, into, row], theme, page) { moved = ended; }
        else if row[1] > lowest[1] && lowest[1] > into[1] && free(lowest) { move_to(&mut moved, lowest); }
        slide.elements[at] = moved;
    }
}

/// Puts on slides that were made anew what the others have from their layouts since it was switched on for the deck: a date, a footer and a number, each where the slide shows
/// none and it is `wanted`. Those that a slide `had` come back as they were, in their places on its layout. Unless they may be `crowded`, one whose words would lie on something of the slide is left out.
pub(crate) fn complete(deck: &mut crate::model::Deck, slides: std::ops::Range<usize>, had: &[crate::model::Element], wanted: impl Fn(&crate::design::SlideLayout, &crate::model::Element) -> bool, crowded: bool) -> Result<()> {
    use crate::model::Element;
    let Some(design) = &deck.design else { return Ok(()); };
    let mut puts = Puts::new(design, deck.width, deck.height);
    for index in slides {
        let slide = &mut deck.slides[index];
        let Some(layout) = design.layout_or_first(slide.layout_id.as_deref()) else { continue; };
        let words = |element: &&Element| matches!(element, Element::Text { text, .. } if !text.trim().is_empty());
        let had = |kind| had.iter().filter(words).find(|element| special(element).is_some_and(|own| own.kind == kind));
        // A composition has given the footer the words of its layout.
        for element in &mut slide.elements {
            let (Some(own), Some(template)) = (special(element).and_then(|placeholder| had(placeholder.kind)), special(element).and_then(|placeholder| furniture(&layout.elements, placeholder.kind))) else { continue; };
            if let (Element::Text { text, format, .. }, Element::Text { text: words, format: own, .. }, Element::Text { text: given, .. }) = (element, own, template) {
                if text == given && text != words { text.clone_from(words); format.paragraphs.clone_from(&own.paragraphs); }
            }
        }
        let made = |template: &Element| match had(special(template)?.kind) {
            Some(own) => Some(crate::design::inherit(own, template)),
            None => Some(template).filter(|_| !offered(template) && wanted(layout, template)).filter(words).map(|template| instantiate(template, &format!("slide:{}", slide.id), index + 1)),
        };
        let mut missing: Vec<Element> = ORDER.into_iter().filter(|kind| !has_kind(&slide.elements, *kind)).filter_map(|kind| furniture(&layout.elements, kind).and_then(made)).collect();
        let (first, brought) = (slide.elements.len(), kept(slide));
        loop {
            for made in &missing { put(slide, made.clone(), made)?; }
            puts.settle(slide, layout);
            let theme = crate::design::master_theme(design, &layout.master_id);
            let Some(at) = (first..slide.elements.len()).find(|at| !crowded && !clear(slide, *at, theme, puts.page.1)) else { break; };
            missing.remove(at - first);
            slide.elements.truncate(first);
            for (at, element) in &brought { slide.elements[*at] = element.clone(); }
        }
    }
    Ok(())
}

/// The dates, footers and numbers of a slide as they are, and where each of them is.
fn kept(slide: &crate::model::Slide) -> Vec<(usize, crate::model::Element)> {
    slide.elements.iter().enumerate().filter(|(_, element)| special(element).is_some()).map(|(at, element)| (at, element.clone())).collect()
}

/// Whether the words of a date, a footer or a number of a slide lie on nothing there. The later ones of the three have made room for it.
fn clear(slide: &crate::model::Slide, at: usize, theme: &crate::design::Theme, page: f64) -> bool {
    let field = &slide.elements[at];
    let order = |element: &crate::model::Element| special(element).and_then(|own| ORDER.iter().position(|kind| *kind == own.kind));
    slide.elements.iter().enumerate().all(|(other, element)| other == at || order(element) > order(field) || spares(element, field, frame(field), theme, page))
}

/// Where a new date, footer or number stands, and the look of its text. `clear` tells whether nothing else is there.
#[derive(PartialEq)]
struct Place { frame: [f64; 4], size: f64, color: String, bold: bool, format: crate::model::TextFormat, clear: bool }

impl Place {
    fn of(element: &crate::model::Element) -> Option<Self> {
        let crate::model::Element::Text { x, y, width, height, font_size, color, bold, format, .. } = element else { return None; };
        let format = crate::model::TextFormat { placeholder: None, inherit_layout: false, paragraphs: Vec::new(), ..format.clone() };
        Some(Self { frame: [*x, *y, *width, *height], size: *font_size, color: color.clone(), bold: *bold, format, clear: true })
    }

    /// At the foot of the page, for a master that has none of the three. The text is `factor` times as large as on the usual page.
    fn at_foot((width, height): (f64, f64), kind: crate::model::PlaceholderKind, factor: f64) -> Self {
        use crate::model::PlaceholderKind;
        let (left, share) = match kind { PlaceholderKind::Date => (0.05, 0.25), PlaceholderKind::SlideNumber => (0.85, 0.10), _ => (0.32, 0.5) };
        let format = crate::model::TextFormat { font_family: Some("@minor".into()), ..Default::default() };
        Self { frame: [width * left, height - 48.0 * factor, width * share, 32.0 * factor], size: 16.0 * factor, color: "@dk1".into(), bold: false, format, clear: true }
    }

    fn set(&self, element: &mut crate::model::Element) {
        drop_repeated(element);
        let crate::model::Element::Text { x, y, width, height, font_size, color, bold, format, .. } = element else { return; };
        [*x, *y, *width, *height] = self.frame;
        (*font_size, *bold) = (self.size, self.bold);
        color.clone_from(&self.color);
        *format = crate::model::TextFormat { placeholder: format.placeholder.take(), inherit_layout: format.inherit_layout, paragraphs: std::mem::take(&mut format.paragraphs), ..self.format.clone() };
    }

    /// Whether an element still is as `set` has made it.
    fn holds(&self, element: &crate::model::Element) -> bool {
        let near = |one: f64, other: f64| (one - other).abs() < 0.1;
        Self::of(element).is_some_and(|own| own.frame.into_iter().zip(self.frame).all(|(one, other)| near(one, other)) && near(own.size, self.size) && own.color == self.color && own.bold == self.bold && own.format == self.format)
    }
}

/// Takes out of the paragraphs of a text what they repeat of the look of its frame, as a file makes them do. They would keep it beside another one.
pub(crate) fn drop_repeated(element: &mut crate::model::Element) {
    let crate::model::Element::Text { font_size, color, bold, format, .. } = element else { return; };
    let frame = crate::rich_text::RunStyle::frame(*font_size, color, *bold, format);
    for paragraph in &mut format.paragraphs {
        if paragraph.alignment == Some(format.alignment) { paragraph.alignment = None; }
        if paragraph.bullet == Some(format.bullet) { paragraph.bullet = None; }
        if paragraph.line_spacing == Some(crate::rich_text::OPEN) { paragraph.line_spacing = None; }
        for run in &mut paragraph.runs { run.style.drop_frame_style(&frame); }
    }
}

fn follows(element: &crate::model::Element) -> bool { matches!(element, crate::model::Element::Text { format, .. } if format.inherit_layout) }

/// Whether an element is a line in the margin at the foot of the page, which is `height` high. It begins at 85 % of that or lower and takes a tenth of it at most, like
/// those of the presets (from 87 %) and nearly all at the foot of the templates of PowerPoint (from 87 % too, 4 to 6 % high).
fn low(element: &crate::model::Element, height: f64) -> bool {
    let (_, x, y, width, tall) = element.bounds();
    crate::model::covered(element) == [x, y, width, tall] && y > height * 0.85 - 0.01 && tall < height * 0.1 + 0.01
}

/// The footer, the number or the date of a master or a layout, in whose row one of another kind goes: a line at the foot of the page, which is `height` high. A footer
/// at the top, a number halfway up or a tall one at the edge has no row for others.
fn neighbor(elements: &[crate::model::Element], kind: crate::model::PlaceholderKind, height: f64) -> Option<&crate::model::Element> {
    use crate::model::PlaceholderKind::{Date, Footer, SlideNumber};
    [Footer, SlideNumber, Date].into_iter().filter(|other| *other != kind).filter_map(|other| furniture(elements, other)).find(|element| low(element, height))
}

/// What the words of a line at the foot of a page leave free behind them. The frame of a source line goes across the page, however short it is. A line that is centered or
/// stands at the right has no such place, and neither has one that cannot be measured.
fn behind(element: &crate::model::Element, theme: &crate::design::Theme, page: f64) -> Option<[f64; 4]> {
    use crate::model::{Element, TextAlign};
    let Element::Text { x, y, width, height, text, font_size, bold, format, .. } = element else { return None; };
    if !low(element, page) || format.paragraphs.iter().filter_map(|paragraph| paragraph.alignment).chain([format.alignment]).any(|alignment| alignment != TextAlign::Left) { return None; }
    let [inset, _, across, _] = element.content_frame();
    let words = crate::layout::text_width(text, *font_size, *bold, format, theme).ok()?;
    let end = inset + words + font_size;
    (words < across && end < *width).then_some([x + end, *y, width - end, *height])
}

/// Whether the words of a line at the foot of a page end in front of this place.
fn ends_before(element: &crate::model::Element, place: f64, theme: &crate::design::Theme, page: f64) -> bool { behind(element, theme, page).is_some_and(|[left, ..]| left <= place + 0.01) }

/// Where a footer begins in this place behind the words of a line that stands there. `None` is for one that has no room there, and for a date or a number.
fn begin_behind(line: &crate::model::Element, field: &crate::model::Element, [x, _, width, height]: [f64; 4], theme: &crate::design::Theme, page: f64) -> Option<f64> {
    use crate::model::{Element, PlaceholderKind, TextAlign};
    let Element::Text { text, font_size, bold, format, .. } = field else { return None; };
    if format.alignment != TextAlign::Left || special(field).is_none_or(|own| own.kind != PlaceholderKind::Footer) { return None; }
    let from = behind(line, theme, page)?[0].max(x);
    let needs = crate::layout::text_width(text, *font_size, *bold, format, theme).ok()? + width - format.padded(width, height)[2];
    (from + needs <= x + width).then_some(from)
}

/// Whoever opens a file can have its dates in a longer form.
const LONGER: f64 = 1.25;

/// The part of a place in which the letters of a date, a footer or a number stand, over its whole width. The line has some room above and below them.
fn strip(field: &crate::model::Element, [x, y, width, height]: [f64; 4]) -> [f64; 4] {
    use crate::model::{Element, VerticalAlign};
    let Element::Text { font_size, format, .. } = field else { return [x, y, width, height]; };
    let ([left, top, across, tall], line) = (format.padded(width, height), crate::rich_text::open_line(*font_size));
    let from = match format.vertical { VerticalAlign::Top => 0.0, VerticalAlign::Middle => (tall - line) / 2.0, VerticalAlign::Bottom => tall - line };
    [x + left, y + top + from + line * 0.15, across, line * 0.75]
}

/// Whether an element leaves the words of a date, a footer or a number free that stands in this place. They are measured only for what reaches into their strip.
fn spares(element: &crate::model::Element, field: &crate::model::Element, place: [f64; 4], theme: &crate::design::Theme, page: f64) -> bool {
    use crate::model::{Element, PlaceholderKind, TextAlign};
    let [left, top, across, tall] = strip(field, place);
    if opens(element, [left, top, across, tall]) { return true; }
    let Element::Text { text, font_size, bold, format, .. } = field else { return false; };
    let Ok(words) = crate::layout::text_width(text, *font_size, *bold, format, theme) else { return false; };
    let words = (words * if special(field).is_some_and(|own| own.kind == PlaceholderKind::Date) { LONGER } else { 1.0 }).min(across);
    let left = left + match format.alignment { TextAlign::Center => (across - words) / 2.0, TextAlign::Right => across - words, _ => 0.0 };
    apart(element, [left, top, words, tall]) || ends_before(element, left, theme, page)
}

/// Gives a date, a footer or a number of a slide a place of its own.
fn move_to(element: &mut crate::model::Element, place: [f64; 4]) {
    let crate::model::Element::Text { x, y, width, height, format, .. } = element else { return; };
    [*x, *y, *width, *height] = place;
    format.inherit_layout = false;
}

fn frame(element: &crate::model::Element) -> [f64; 4] { let (_, x, y, width, height) = element.bounds(); [x, y, width, height] }

/// Whether there is something to read in an element.
fn written(element: &crate::model::Element) -> bool {
    use crate::model::Element;
    matches!(element, Element::Text { .. } | Element::Table { .. } | Element::Chart { .. }) || matches!(element, Element::Shape { text, .. } if !text.trim().is_empty())
}

/// Whether an element stands beside, above or below this place, and not in it.
fn apart(element: &crate::model::Element, [x, y, width, height]: [f64; 4]) -> bool {
    let [left, top, across, down] = crate::model::covered(element);
    left > x + width - 0.5 || left + across < x + 0.5 || top > y + height - 0.5 || top + down < y + 0.5
}

/// Whether an element leaves this place free. A picture or an area that holds all of the place is the ground that it stands on.
fn leaves(element: &crate::model::Element, place: [f64; 4]) -> bool {
    let ([left, top, across, down], [x, y, width, height]) = (crate::model::covered(element), place);
    let below = left <= x && top <= y && left + across >= x + width && top + down >= y + height;
    apart(element, place) || below && !written(element)
}

/// `leaves` for what stands on a slide. A group with words in it is a diagram there, and that is no ground for anything else.
fn opens(element: &crate::model::Element, place: [f64; 4]) -> bool {
    fn worded(element: &crate::model::Element) -> bool { matches!(element, crate::model::Element::Group { children, .. } if children.iter().any(|child| written(child) || worded(child))) }
    leaves(element, place) && (apart(element, place) || !worded(element))
}

/// Left and right edge of the widest part between two others in which nothing stands. What has `taken` its part there keeps a gap on both sides.
fn opening(mut taken: Vec<[f64; 2]>, [from, end]: [f64; 2], gap: f64) -> [f64; 2] {
    taken.sort_by(|one, other| one[0].total_cmp(&other[0]));
    let (mut from, mut widest) = (from, [from; 2]);
    for [left, right] in taken.into_iter().map(|[left, right]| [left - gap, right + gap]).chain([[end; 2]]) {
        if left.min(end) - from > widest[1] - widest[0] { widest = [from, left.min(end)]; }
        from = from.max(right);
    }
    widest
}

/// The place of a new date, footer or number on a master or on one of its layouts. It has the height and the text of the others that stand at the foot (`neighbor`),
/// and goes into their row or, where they leave no room in it, right above it. On a layout that leaves the row of its master out, as a cover does, it lines up with
/// the last text. Without any others it stands at the foot of the page. The templates of a preset have a place for a number, and a look for a footer. Where
/// all that is free is taken, it lies on the shapes of the layout and not on a text.
fn place(page: (f64, f64), master: &crate::design::Master, layout: Option<&crate::design::SlideLayout>, kind: crate::model::PlaceholderKind) -> Place {
    use crate::model::{covered, Element, PlaceholderKind, TextAlign, TextFormat};
    let own = layout.map_or(&master.elements, |layout| &layout.elements);
    // A picture that fills the page is the ground of the words, as far as these reach. Beside them it is as good as taken.
    let beside_words;
    let (mut on_picture, mut words_end) = (false, page.0);
    let own = if own.iter().any(crate::preset_stages::is_picture_place) {
        let right = own.iter().find(|element| matches!(element, Element::Text { format, .. } if format.placeholder.as_ref().is_some_and(|placeholder| placeholder.kind == PlaceholderKind::Title))).map_or(page.0, |title| { let (_, x, _, width, _) = title.bounds(); x + width });
        words_end = right;
        beside_words = own.iter().map(|element| {
            let mut element = element.clone();
            if crate::preset_stages::is_picture_place(&element) { if let Element::Text { x, width, height, .. } = &mut element { if *width >= page.0 && *height >= page.1 { (*x, *width) = (right, page.0 - right); on_picture = true; } } }
            element
        }).collect::<Vec<_>>();
        &beside_words
    } else { own };
    let template = own.iter().find(|element| from_preset(element) && special(element).is_some_and(|other| other.kind == kind));
    if let (PlaceholderKind::SlideNumber, Some(place)) = (kind, template.and_then(Place::of)) { return place; }
    let factor = crate::canvas::share(page).0.max(1.0);
    let foot = Place::at_foot(page, kind, factor);
    let ((width, height), [left, _, across, _]) = (page, foot.frame);
    let beside = template.or_else(|| neighbor(own, kind, height));
    let Some(next @ Element::Text { y, height: tall, font_size, color, bold, format, .. }) = beside.or_else(|| neighbor(&master.elements, kind, height)) else { return foot; };
    let mut place = Place { frame: foot.frame, size: *font_size, color: color.clone(), bold: *bold, format: TextFormat { font_family: format.font_family.clone(), vertical: format.vertical, padding: format.padding.clone(), ..Default::default() }, clear: false };
    let drawn: Vec<&Element> = layout.filter(|layout| !layout.hides_master()).into_iter().flat_map(|_| &master.elements).filter(|element| !matches!(element, Element::Text { format, .. } if format.placeholder.is_some())).collect();
    // No slide shows the footer of a preset beside one that was added.
    let replaced = |element: &Element, other| from_preset(element) && furniture(own, other).is_some_and(|shown| !from_preset(shown));
    let others = own.iter().filter(|element| special(element).is_none_or(|other| other.kind != kind && !replaced(element, other.kind)));
    let there: Vec<&Element> = others.clone().chain(drawn.iter().copied()).collect();
    let free = |there: &[&Element], frame: &[f64; 4]| { let [x, y, wide, tall] = *frame; x >= 0.0 && y >= 0.0 && x + wide <= width && y + tall <= height && there.iter().all(|element| leaves(element, *frame)) };
    let (y, tall, gap) = (*y, *tall, tall / 6.0);
    // What the neighbor stands on itself, such as a line of the master, keeps no other out of its row, and neither do more thin lines then. A neighbor on the
    // master stands on no shape of the layout.
    let under = |element: &Element| !written(element) && !leaves(element, covered(next));
    let ruled = if beside.is_some() { &there } else { &drawn }.iter().any(|element| under(element));
    let row: Vec<&Element> = there.iter().copied().filter(|element| !ruled || written(element) || !under(element) && covered(element)[3] > gap).collect();
    if let (Some(layout), None) = (layout, beside) {
        let bottom = |element: &Element| { let [_, top, _, down] = covered(element); top + down };
        let last = others.filter(|element| matches!(element, Element::Text { .. }) && !crate::preset_stages::is_picture_place(element)).max_by(|one, other| bottom(one).total_cmp(&bottom(other)));
        let same = self::place(page, master, None, kind);
        // A layout that leaves out the shapes of its master can have another ground, on which its own texts are readable.
        if same.frame[1] == y && free(&row, &same.frame) { return match last { Some(Element::Text { color, .. }) if layout.hides_master() => Place { color: color.clone(), ..same }, _ => same }; }
        if let Some(text @ Element::Text { x, width, color, format, .. }) = last {
            // Beside a picture the words have a column of their own, and a number stands at the end of it. On one it begins with them where it can, so that
            // the picture stays clear behind them.
            let pictured = kind == PlaceholderKind::SlideNumber && own.iter().any(crate::preset_stages::is_picture_place);
            place.color.clone_from(color);
            let across = across.min(*width);
            let aligned: &[TextAlign] = if pictured && on_picture { &[TextAlign::Left, TextAlign::Right] } else if pictured { &[TextAlign::Right] } else { &[format.alignment] };
            for alignment in aligned {
                place.format.alignment = *alignment;
                let x = match alignment { TextAlign::Center => x + (width - across) / 2.0, TextAlign::Right => x + width - across, _ => *x };
                if let Some(frame) = [y, bottom(text) + gap].map(|top| [x, top, across, tall]).into_iter().find(|frame| free(&there, frame)) { return Place { frame, clear: true, ..place }; }
            }
        }
    }
    let texts: Vec<&Element> = there.iter().copied().filter(|element| written(element)).collect();
    let x = beside.map(|element| element.bounds().1).filter(|x| kind != PlaceholderKind::SlideNumber && x + across <= width).unwrap_or(left);
    let within = |there: &[&Element]| {
        let row = [width * 0.05, y, width * 0.9, tall];
        let taken = there.iter().filter(|element| !leaves(element, row)).map(|element| { let [left, _, wide, _] = covered(element); [left, left + wide] }).collect();
        let [from, to] = opening(taken, [row[0], row[0] + row[2]], 8.0 * factor);
        let open = across.min(to - from);
        // A number ends with the words beside a picture.
        vec![[left, y, across, tall], [if kind == PlaceholderKind::SlideNumber { (to.min(words_end) - open).max(from) } else { from }, y, open, tall]]
    };
    let above = |there: &[&Element]| {
        // Above a line, too, that runs over the row.
        let edge = there.iter().map(|element| covered(element)).filter(|[left, top, wide, _]| *left < x + across && left + wide > x && (y - gap - tall..y).contains(top)).map(|[_, top, ..]| top).fold(y, f64::min);
        vec![[x, edge - gap - tall, across, tall]]
    };
    for (there, spots, clear) in [(&there, within(&there), true), (&row, within(&row), true), (&there, above(&there), true), (&texts, within(&texts), false), (&texts, above(&texts), false)] {
        if let Some(frame) = spots.into_iter().find(|frame| frame[2] >= across * 0.4 && free(there, frame)) { return Place { frame, clear, ..place }; }
    }
    place
}

/// Whether a date, footer or number of a master or a layout still is as `place` has it. It was put beside those that were there then, and any of the others can
/// have come later, to the master or to the layout.
fn as_put(page: (f64, f64), master: &crate::design::Master, layout: Option<&crate::design::SlideLayout>, element: &crate::model::Element) -> bool {
    use crate::{design::{Master, SlideLayout}, model::{Element, PlaceholderKind::{self, Date, Footer, SlideNumber}}};
    let Some(kind) = special(element).map(|placeholder| placeholder.kind) else { return false; };
    let [one, other] = match kind { Date => [Footer, SlideNumber], Footer => [SlideNumber, Date], _ => [Footer, Date] };
    let choices = [&[] as &[PlaceholderKind], &[one], &[other], &[one, other]];
    let before = |elements: &[Element], later: &[PlaceholderKind]| elements.iter().filter(|own| from_preset(own) || special(own).is_none_or(|field| !later.contains(&field.kind))).cloned().collect::<Vec<_>>();
    choices.iter().any(|later| {
        let master = Master { elements: before(&master.elements, later), ..master.clone() };
        let Some(layout) = layout else { return place(page, &master, None, kind).holds(element); };
        choices.iter().any(|later| place(page, &master, Some(&SlideLayout { elements: before(&layout.elements, later), ..layout.clone() }), kind).holds(element))
    })
}

/// A date at the right end of a line at the foot of a slide: one on which it would lie in one of these places, such as the footer or a source line, or else the footer of the
/// deck wherever it is. The words of the line, and whatever else stands there, must leave it the room.
fn line_end(others: &[&crate::model::Element], date: &crate::model::Element, places: [[f64; 4]; 3], theme: &crate::design::Theme, page: f64) -> Option<crate::model::Element> {
    use crate::model::{covered, Element, TextAlign};
    let Element::Text { width, text, font_size, bold, format, .. } = date else { return None; };
    let needs = crate::layout::text_width(text, *font_size, *bold, format, theme).ok()? * LONGER + width - date.content_frame()[2];
    let met = |line: &Element| !places.iter().all(|place| opens(line, *place));
    let mut lines: Vec<&Element> = others.iter().copied().filter(|line| met(line) || special(line).is_some()).collect();
    // The footer and the number of the deck are its first company.
    lines.sort_by_key(|line| (!met(line), special(line).is_none()));
    lines.into_iter().find_map(|line| {
        let [left, top, across, tall] = behind(line, theme, page)?;
        let high = tall.max(crate::rich_text::open_line(*font_size));
        let mut date = date.clone();
        drop_repeated(&mut date);
        if let (Element::Text { format, .. }, Element::Text { format: own, .. }) = (&mut date, line) { (format.alignment, format.vertical) = (TextAlign::Right, own.vertical); }
        let row = [left, top + (tall - high) / 2.0, across, high];
        // What begins right behind the line keeps its gap, too.
        let there = others.iter().filter(|other| !std::ptr::eq(**other, line) && !opens(other, strip(&date, [row[0], row[1], row[2] + font_size, row[3]])));
        let taken = there.map(|other| { let [from, _, wide, _] = covered(other); [from, behind(other, theme, page).map_or(from + wide, |[end, ..]| end)] }).collect();
        let [from, to] = opening(taken, [left, left + across], *font_size);
        let wide = width.min(to - from);
        let place = [to - wide, row[1], wide, high];
        if wide < needs || place[1] + high > page + 0.01 || !others.iter().all(|other| spares(other, &date, place, theme, page)) { return None; }
        move_to(&mut date, place);
        Some(date)
    })
}

/// The fields that make room for the content of their slides: their `templates`, which are the ID of a layout and the index of a placeholder there, and as they `were` those that
/// had left them, each with the ID of its slide.
#[derive(Default)]
pub(crate) struct Moved { pub(crate) templates: std::collections::BTreeSet<(String, u32)>, were: Vec<(String, crate::model::Element)> }

/// Puts the fields that `Puts::settle` has moved back to their templates, so that they go along with them.
pub(crate) fn step_back(deck: &mut crate::model::Deck) -> Result<Moved> {
    use crate::model::Element;
    let mut found = Moved::default();
    let Some(design) = &deck.design else { return Ok(found); };
    let mut puts = Puts::new(design, deck.width, deck.height);
    let stand = |element: &Element| (frame(element), match element { Element::Text { format, .. } => (format.alignment, format.vertical), _ => Default::default() });
    for slide in &mut deck.slides {
        let Some(layout) = design.layout_or_first(slide.layout_id.as_deref()) else { continue; };
        let mut moved: Vec<(usize, &Element)> = Vec::new();
        for (at, element) in slide.elements.iter().enumerate().filter(|(_, element)| special(element).is_some() && !follows(element)) {
            let template = layout.elements.iter().find(|template| special(template) == special(element));
            if let Some(template) = template { if puts.placed(layout, template) { moved.push((at, template)); } }
        }
        // They have found their places together. One that somebody has moved is not where they would be, and is content for the others.
        while !moved.is_empty() {
            let own = kept(slide);
            for (at, template) in &moved {
                drop_repeated(&mut slide.elements[*at]);
                if let Element::Text { x, y, width, height, format, .. } = &mut slide.elements[*at] { ([*x, *y, *width, *height], (format.alignment, format.vertical)) = stand(template); }
                crate::design::follow_layout(&mut slide.elements[*at..=*at], layout, |_| true)?;
            }
            let backs: Vec<Element> = moved.iter().map(|(at, _)| slide.elements[*at].clone()).collect();
            puts.settle(slide, layout);
            let same = |at: usize| own.iter().any(|(other, own)| {
                let ((now, look), (before, other_look)) = (stand(&slide.elements[at]), stand(own));
                *other == at && look == other_look && now.iter().zip(before).all(|(one, other)| (one - other).abs() < 0.1)
            });
            let held: Vec<bool> = moved.iter().zip(&backs).map(|((at, _), back)| follows(back) && !follows(&slide.elements[*at]) && same(*at)).collect();
            for (at, element) in own { slide.elements[at] = element; }
            if held.iter().all(|held| *held) {
                for ((at, template), back) in moved.into_iter().zip(backs) {
                    found.templates.extend(special(template).map(|placeholder| (layout.id.clone(), placeholder.index)));
                    found.were.push((slide.id.clone(), std::mem::replace(&mut slide.elements[at], back)));
                }
                break;
            }
            moved = moved.into_iter().zip(held).filter(|(_, held)| *held).map(|(field, _)| field).collect();
        }
    }
    Ok(found)
}

/// The templates whose fields make room for the content of a slide.
pub(crate) fn placed(deck: &crate::model::Deck) -> std::collections::BTreeSet<(String, u32)> {
    let Some(design) = &deck.design else { return Default::default(); };
    let mut puts = Puts::new(design, deck.width, deck.height);
    let fields = design.layouts.iter().flat_map(|layout| layout.elements.iter().filter_map(move |element| Some((layout, element, special(element)?.index))));
    fields.filter(|(layout, element, _)| puts.placed(layout, element)).map(|(layout, _, index)| (layout.id.clone(), index)).collect()
}

/// Looks again for the places of the fields on all slides that have one of these templates. They have made room for the content of a slide before, and do so wherever the
/// templates stand now. One that looks as it did keeps its paragraphs, for a file can say more in them than AISlide writes.
pub(crate) fn step_aside_from(deck: &mut crate::model::Deck, moved: &Moved) {
    use crate::model::{Element, TextFormat};
    let Some(design) = &deck.design else { return; };
    let look = |element: &Element| match element { Element::Text { text, font_size, color, bold, format, .. } => Some((text.clone(), *font_size, color.clone(), *bold, TextFormat { paragraphs: Vec::new(), vertical: Default::default(), padding: None, ..format.clone() })), _ => None };
    let templates = &moved.templates;
    let mut puts = Puts::new(design, deck.width, deck.height);
    for layout in &design.layouts {
        let own = layout.elements.iter().filter(|element| special(element).is_some_and(|field| templates.contains(&(layout.id.clone(), field.index))));
        puts.known.extend(own.map(|element| ((layout.id.as_str(), element.bounds().0), true)));
    }
    for slide in &mut deck.slides {
        let Some(layout) = design.layout_or_first(slide.layout_id.as_deref()) else { continue; };
        let one = |element: &crate::model::Element| follows(element) && special(element).is_some_and(|placeholder| templates.contains(&(layout.id.clone(), placeholder.index)));
        if slide.elements.iter().any(one) { puts.settle(slide, layout); }
        for (_, was) in moved.were.iter().filter(|(owner, _)| *owner == slide.id) {
            let Some(now) = slide.elements.iter_mut().find(|now| now.bounds().0 == was.bounds().0 && look(now) == look(was)) else { continue; };
            if let (Element::Text { format, .. }, Element::Text { format: own, .. }) = (now, was) { format.paragraphs.clone_from(&own.paragraphs); }
        }
    }
}

/// The dates, footers and numbers of a design preset that still are as `set_design_field` has made them: the layout, or `None` for the master, and the ID of
/// the element. Those of version 1 stand at the foot of the page with 16 px text on a page of any size.
pub(crate) fn added(deck: &crate::model::Deck) -> std::collections::BTreeSet<(Option<String>, String)> {
    let page = (f64::from(deck.width), f64::from(deck.height));
    let mut found = std::collections::BTreeSet::new();
    let Some(design) = &deck.design else { return found; };
    let Some(master) = design.masters.iter().find(|master| master.id == "preset-master") else { return found; };
    for layout in std::iter::once(None).chain(design.layouts.iter().filter(|layout| layout.master_id == master.id).map(Some)) {
        for element in layout.map_or(&master.elements, |layout| &layout.elements).iter().filter(|element| !from_preset(element)) {
            let Some(kind) = special(element).map(|placeholder| placeholder.kind) else { continue; };
            // Beside a picture they stand as on the master where their row has no room for them (`settle_added`).
            let as_there = |own: &crate::model::Element| special(own).is_some_and(|field| field.kind == kind) && !from_preset(own) && Place::of(own).is_some_and(|place| place.holds(element)) && as_put(page, master, None, own);
            let as_on_master = || layout.is_some_and(|layout| layout.elements.iter().any(crate::preset_stages::is_picture_place)) && master.elements.iter().any(as_there);
            if as_put(page, master, layout, element) || Place::at_foot(page, kind, 1.0).holds(element) || as_on_master() { found.insert((layout.map(|layout| layout.id.clone()), element.bounds().0.to_owned())); }
        }
    }
    found
}

/// Brings what `added` has found to the places that the templates of another preset have for it, as if it was added now, and tells which templates of layouts
/// have moved: the ID of the layout and the index of the placeholder. Where one of them finds no room, all of that master or layout stay, but for a layout
/// with a picture. A layout that the templates before did not have gets the fields of the master at the places that it has for them, if there are `others`
/// than before.
pub(crate) fn settle_added(design: &mut crate::design::Design, slides: &mut [crate::model::Slide], added: &std::collections::BTreeSet<(Option<String>, String)>, page: (f64, f64), others: bool) -> std::collections::BTreeSet<(String, u32)> {
    use crate::{design::Design, model::{Element, PlaceholderKind}};
    let look = |element: &Element| match element { Element::Text { font_size, color, bold, format, .. } => Some((crate::rich_text::RunStyle::frame(*font_size, color, *bold, format), format.alignment, format.bullet)), _ => None };
    fn list(design: &mut Design, master: usize, layout: Option<usize>) -> &mut Vec<Element> { match layout { Some(at) => &mut design.layouts[at].elements, None => &mut design.masters[master].elements } }
    let mut moved = std::collections::BTreeSet::new();
    let Some(master) = design.masters.iter().position(|master| master.id == "preset-master") else { return moved; };
    let layouts: Vec<usize> = (0..design.layouts.len()).filter(|at| design.layouts[*at].master_id == "preset-master").collect();
    for layout in std::iter::once(None).chain(layouts.into_iter().map(Some)) {
        let owner = layout.map(|at| design.layouts[at].id.clone());
        let before = list(design, master, layout).clone();
        let (mut taken, kept): (Vec<Element>, Vec<Element>) = before.iter().cloned().partition(|element| added.contains(&(owner.clone(), element.bounds().0.to_owned())));
        if let Some(owner) = owner.as_ref().filter(|_| others) {
            let lacks = |kind| !before.iter().any(|own| !from_preset(own) && special(own).is_some_and(|other| other.kind == kind));
            let of_master = design.masters[master].elements.iter().filter(|element| added.contains(&(None, element.bounds().0.to_owned())) && special(element).is_some_and(|field| lacks(field.kind)));
            taken.extend(of_master.map(|element| instantiate(element, &format!("layout:{owner}"), 1)));
        }
        if taken.is_empty() { continue; }
        // The date goes where the others leave room in their row, and first into a row that nothing is in yet.
        let row = layout.is_none() || neighbor(&kept, PlaceholderKind::Date, page.1).is_some();
        taken.sort_by_key(|element| { let rank = match special(element).map(|placeholder| placeholder.kind) { Some(PlaceholderKind::Footer) => 0, Some(PlaceholderKind::SlideNumber) => 1, _ => 2 }; if row { rank } else { 2 - rank } });
        *list(design, master, layout) = kept;
        let (mut settled, mut room) = (Vec::new(), true);
        for mut element in taken {
            let Some((kind, index)) = special(&element).map(|placeholder| (placeholder.kind, placeholder.index)) else { continue; };
            let place = place(page, &design.masters[master], layout.map(|at| &design.layouts[at]), kind);
            let stays = place.holds(&element);
            if !stays { place.set(&mut element); }
            room &= place.clear && !matches!(crate::layout::first_overflow(std::slice::from_ref(&element), crate::design::master_theme(design, "preset-master")), Ok(Some(_)));
            list(design, master, layout).push(element.clone());
            if !stays { settled.push((index, element)); }
        }
        // Words beside a picture may leave no row that has room for all of them. They stand as on the master then, from whatever design they come.
        let given_up: Vec<PlaceholderKind> = if !room && before.iter().any(crate::preset_stages::is_picture_place) { design.masters[master].elements.iter().filter(|element| !from_preset(element)).filter_map(special).map(|field| field.kind).collect() } else { Vec::new() };
        let elements = list(design, master, layout);
        *elements = before;
        elements.retain(|element| !added.contains(&(owner.clone(), element.bounds().0.to_owned())) || special(element).is_none_or(|field| !given_up.contains(&field.kind)));
        if !room { continue; }
        for (index, element) in settled {
            let own = elements.iter_mut().find(|own| own.bounds().0 == element.bounds().0);
            let restyled = own.as_ref().is_some_and(|own| look(own) != look(&element));
            match own { Some(own) => *own = element, None => elements.push(element) }
            let Some(owner) = &owner else { continue; };
            let on_slides = slides.iter_mut().filter(|slide| restyled && slide.layout_id.as_ref() == Some(owner)).flat_map(|slide| &mut slide.elements);
            on_slides.filter(|element| follows(element) && special(element).is_some_and(|field| field.index == index)).for_each(drop_repeated);
            moved.insert((owner.clone(), index));
        }
    }
    moved
}

pub fn set_design_field(mut deck: crate::model::Deck, field: DesignField) -> Result<crate::model::Deck> {
    use crate::model::{Element, Placeholder, PlaceholderKind, TextFormat};
    parse_date(&field.reference_date)?; valid_text(&field.text, 4000)?;
    let mut design = deck.design.clone().unwrap_or_else(|| crate::design::Design::starter((deck.width, deck.height)));
    if !design.masters.iter().any(|master| master.id == field.master_id) { return Err(Error::Invalid("master not found".into())); }
    let (kind, label, native) = match field.kind { DesignFieldKind::SlideNumber => (PlaceholderKind::SlideNumber, "slide-number", Some("slidenum")), DesignFieldKind::Date => (PlaceholderKind::Date, "date", Some("datetime1")), DesignFieldKind::Footer => (PlaceholderKind::Footer, "footer", None) };
    // The words the footer of a preset had on each layout. A slide whose footer says something else, such as the source of a composed slide,
    // keeps it.
    let footers: std::collections::BTreeMap<String, String> = design.layouts.iter().filter(|_| kind == PlaceholderKind::Footer).filter_map(|layout| match furniture(&layout.elements, kind) {
        Some(template @ Element::Text { text, .. }) if from_preset(template) => Some((layout.id.clone(), text.clone())),
        _ => None,
    }).collect();
    let indices: std::collections::BTreeSet<_> = design.masters.iter().flat_map(|master| &master.elements).chain(design.layouts.iter().flat_map(|layout| &layout.elements)).filter_map(|element| match element { Element::Text { format, .. } => format.placeholder.as_ref().map(|placeholder| placeholder.index), _ => None }).collect();
    let page = (f64::from(deck.width), f64::from(deck.height));
    let owner = |design: &crate::design::Design| design.masters.iter().position(|master| master.id == field.master_id).unwrap_or_default();
    let layout = field.layout_id.as_ref().and_then(|id| design.layouts.iter().find(|layout| &layout.id == id && layout.master_id == field.master_id));
    let added = place(page, &design.masters[owner(&design)], layout, kind);
    let target = if let Some(id) = &field.layout_id { &mut design.layouts.iter_mut().find(|layout| &layout.id == id && layout.master_id == field.master_id).ok_or_else(|| Error::Invalid("layout owner mismatch".into()))?.elements } else { &mut design.masters.iter_mut().find(|master| master.id == field.master_id).unwrap().elements };
    let position = furniture(target, kind).map(|element| element.bounds().0.to_owned()).and_then(|id| target.iter().position(|element| element.bounds().0 == id));
    let index = position.and_then(|position| special(&target[position]).map(|placeholder| placeholder.index)).or_else(|| (0..=255).find(|index| !indices.contains(index))).ok_or_else(|| Error::Limit("placeholder indices exhausted".into()))?;
    let scope = field.layout_id.as_deref().unwrap_or(&field.master_id);
    let id = position.map(|position| target[position].bounds().0.to_owned()).unwrap_or_else(|| format!("dynamic-{label}-{index}"));
    let dynamic = native.map(|kind| Field { id: instance_id(scope, &id, 0), kind: kind.into() });
    let text = if let Some(dynamic) = &dynamic { dynamic.cached_text(1, &field.reference_date)?.unwrap_or_default() } else { field.text };
    let mut element = position.map(|position| target[position].clone()).unwrap_or_else(|| {
        let mut element = Element::Text { visual: None, id, x: 0.0, y: 0.0, width: 0.0, height: 0.0, text: String::new(), font_size: 0.0, color: String::new(), bold: false, format: TextFormat { placeholder: Some(Placeholder { kind, index }), ..Default::default() } };
        added.set(&mut element);
        element
    });
    if element.visual().is_some_and(|visual| visual.locked) { return Err(Error::Unsupported("locked field template".into())); }
    if position.is_some() {
        set_value(&mut element, &text, native)?;
    } else if let Element::Text { text: content, format, .. } = &mut element {
        *content = text.clone();
        format.paragraphs = vec![crate::rich_text::RichParagraph { runs: vec![crate::rich_text::RichRun { text: text.clone(), style: Default::default(), field: dynamic }], ..Default::default() }];
    }
    if let Some(position) = position { target[position] = element; } else {
        target.push(element.clone());
        // What stands on a layout can leave another place than its master does.
        let master = &design.masters[owner(&design)];
        let without = |layout: &crate::design::SlideLayout| layout.master_id == master.id && field.layout_id.is_none() && !layout.elements.iter().any(|element| !from_preset(element) && special(element).is_some_and(|other| other.kind == kind));
        let places: Vec<Option<Place>> = design.layouts.iter().map(|layout| Some(layout).filter(|layout| without(layout)).map(|layout| place(page, master, Some(layout), kind)).filter(|place| *place != added)).collect();
        for (layout, place) in design.layouts.iter_mut().zip(places) {
            let Some(place) = place else { continue; };
            let mut own = instantiate(&element, &format!("layout:{}", layout.id), 1);
            place.set(&mut own);
            layout.elements.push(own);
        }
    }
    // What has left its place for the content of a slide looks for another one again where a new neighbor comes.
    let moved = step_back(&mut deck)?;
    let layouts: std::collections::BTreeSet<_> = design.layouts.iter().filter(|layout| layout.master_id == field.master_id && field.layout_id.as_ref().is_none_or(|id| &layout.id == id)).map(|layout| layout.id.clone()).collect();
    // The layouts of a file number their placeholders otherwise than its master. What has a field already shows the right value.
    let files: std::collections::BTreeSet<_> = design.layouts.iter().filter(|layout| layout.source_id.is_some()).map(|layout| layout.id.clone()).collect();
    let counterpart = |layout: &str, element: &Element| special(element).is_some_and(|placeholder| placeholder.kind == kind && (placeholder.index == index || files.contains(layout) && !from_preset(element) && (native.is_none() || !has_fields(element))));
    for layout in design.layouts.iter_mut().filter(|layout| layouts.contains(&layout.id)) {
        for element in layout.elements.iter_mut().filter(|element| counterpart(&layout.id, element)) { set_value_on(&format!("layout {}", layout.id), element, &text, native)?; }
    }
    for slide in &mut deck.slides {
        let Some(layout) = design.layout_or_first(slide.layout_id.as_deref()).map(|layout| layout.id.as_str()).filter(|id| layouts.contains(*id)) else { continue; };
        let before = footers.get(layout);
        let bound = |element: &Element| counterpart(layout, element)
            && before.is_none_or(|before| matches!(element, Element::Text { text, .. } if text == before));
        for element in slide.elements.iter_mut().filter(|element| bound(element)) { set_value_on(&format!("slide {}", slide.id), element, &text, native)?; }
    }
    deck = crate::design::update_design_showing(deck, design, Some((kind, &layouts)))?;
    deck = refresh(&deck, &field.reference_date)?;
    step_aside_from(&mut deck, &moved);
    Ok(deck)
}

/// `set_value` for what stands on a layout or a slide already. The author of a file may have typed a date or a number there.
fn set_value_on(owner: &str, element: &mut crate::model::Element, value: &str, kind: Option<&str>) -> Result<()> {
    if kind.is_some() && !has_fields(element) { return Err(Error::Unsupported(format!("{owner}, element {}: the date or the number is typed text and not a field; remove the element, and the field takes its place", element.bounds().0))); }
    set_value(element, value, kind)
}

fn set_value(element: &mut crate::model::Element, value: &str, kind: Option<&str>) -> Result<()> {
    if element.visual().is_some_and(|visual| visual.locked) { return Err(Error::Unsupported("locked field instance".into())); }
    if kind.is_none() {
        if has_fields(element) { return Err(Error::Unsupported("footer contains dynamic fields".into())); }
        *element = crate::rich_text::replace_text_content(element.clone(), value.into())?;
        return Ok(());
    }
    if let crate::model::Element::Text { text, format, .. } = element {
        if format.paragraphs.len() != 1 || format.paragraphs[0].runs.len() != 1 || format.paragraphs[0].runs[0].field.as_ref().map(|field| field.kind.as_str()) != kind { return Err(Error::Unsupported("field template requires one matching dynamic run".into())); }
        format.paragraphs[0].runs[0].text = value.into();
        *text = value.into();
    }
    Ok(())
}

pub(crate) fn display_element(element: &crate::model::Element, slide_number: usize) -> std::borrow::Cow<'_, crate::model::Element> {
    use crate::model::Element;
    if !crate::model::element_list(std::slice::from_ref(element)).iter().any(|element| has_fields(element)) { return std::borrow::Cow::Borrowed(element); }
    let mut result = element.clone();
    match &mut result {
        Element::Group { children, .. } => { for child in children { *child = display_element(child, slide_number).into_owned(); } }
        Element::Text { text, format, .. } | Element::Shape { text, format, .. } => {
            for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs) {
                if run.field.as_ref().is_some_and(|field| field.kind == "slidenum") { run.text = slide_number.to_string(); }
            }
            *text = crate::rich_text::plain_text(&format.paragraphs);
        }
        _ => {}
    }
    std::borrow::Cow::Owned(result)
}

pub(crate) fn propagate_defaults(previous: Option<&crate::design::Design>, deck: &mut crate::model::Deck) -> Result<()> {
    use crate::model::Element;
    let Some(previous) = previous else { return Ok(()); };
    let Some(design) = &mut deck.design else { return Ok(()); };
    fn propagate(before: &[Element], after: &[Element], targets: &mut [Element]) -> Result<()> {
        for old in before.iter().filter(|element| special(element).is_some()) {
            let Some(new) = after.iter().find(|element| special(element) == special(old)) else { continue; };
            let (Element::Text { text: old_text, .. }, Element::Text { text: new_text, format, .. }) = (old, new) else { continue; };
            if old_text == new_text { continue; }
            let kind = format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).find_map(|run| run.field.as_ref()).map(|field| field.kind.as_str());
            if kind.is_some_and(|kind| !matches!(kind, "slidenum" | "datetime1")) { continue; }
            for target in targets.iter_mut().filter(|element| special(element) == special(old) && matches!(element, Element::Text { text, .. } if text == old_text)) { set_value(target, new_text, kind)?; }
        }
        Ok(())
    }
    for layout in &mut design.layouts {
        if let (Some(old), Some(new)) = (previous.masters.iter().find(|master| master.id == layout.master_id), design.masters.iter().find(|master| master.id == layout.master_id)) {
            propagate(&old.elements, &new.elements, &mut layout.elements)?;
        }
    }
    for slide in &mut deck.slides {
        let Some(new) = design.layout_or_first(slide.layout_id.as_deref()) else { continue; };
        if let Some(old) = previous.layouts.iter().find(|layout| layout.id == new.id) {
            propagate(&old.elements, &new.elements, &mut slide.elements)?;
        }
    }
    Ok(())
}

pub fn capabilities() -> serde_json::Value {
    serde_json::json!({
        "master_theme_override":true,"default_theme_preserves_explicit_masters":true,"native_theme_copy_on_write":true,
        "field_kinds":["slidenum","aislide_slidetotal","datetime1","datetime2","datetime3","datetime4","datetime5","datetime6","datetime7","datetime8","datetime9","datetime10","datetime11","datetime12","datetime13"],"placeholder_kinds":["slide_number","date","footer"],
        "scopes":["master","layout"],"reference_date":"caller supplied YYYY-MM-DD","page_number_projection":true,
        "native_fields":true,"native_field_cache_refresh":true,"unknown_fields":"preserved without evaluation",
        "notes_master":true,"handout_master":true,"rich_notes":true,"table_fields":false,"office_recalculation_verified":false,
        "studio":{"master_theme":true,"master_layout_fields":true,"review_field_scope":true},
        "limitations":["Only en-US date formats are evaluated. datetime8..13 require explicit HH:mm:ss; omitted time and other locales retain caches.","Dates use explicit refreshed caches; no clock or locale inference.","Unknown fields and changed unmodeled native paragraphs fail closed; unchanged field metadata is preserved.","Native auxiliary master removal and notes-page resizing are unsupported. Handout imposition is not implemented.","Shared master page caches remain untouched; per-page preview is a read-only projection.","Office recalculation and visual parity have not been verified."]
    })
}

pub(crate) fn evaluation_warnings(deck: &crate::model::Deck, reference_time: Option<&str>, locale: &str) -> Vec<String> {
    let mut kinds = std::collections::BTreeSet::new();
    for slide in &deck.slides {
        for element in crate::model::element_list(&slide.elements) {
            if let crate::model::Element::Text { format, .. } | crate::model::Element::Shape { format, .. } = element {
                kinds.extend(format.paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter_map(|run| run.field.as_ref().map(|field| field.kind.clone())));
            }
        }
        kinds.extend(slide.notes_paragraphs.iter().flat_map(|paragraph| &paragraph.runs).filter_map(|run| run.field.as_ref().map(|field| field.kind.clone())));
    }
    kinds.into_iter().filter_map(|kind| {
        let reason = if !supported_kind(&kind) { "unknown field type" } else if kind != "slidenum" && kind != SLIDE_TOTAL && locale != "en-US" { "unsupported date locale" }
            else if reference_time.is_none() && matches!(kind.as_str(), "datetime8" | "datetime9" | "datetime10" | "datetime11" | "datetime12" | "datetime13") { "explicit reference time required" } else { return None; };
        Some(format!("{kind}: cached text retained ({reason})"))
    }).collect()
}

/// The link to compare with that of the layout: a text has its own besides the style that it takes from there (`design::inherit`). The versions
/// before took such a text for one with a look of its own.
fn compared_link(template: &crate::model::TextFormat, instance: &crate::model::TextFormat) -> Option<String> {
    if instance.hyperlink.is_some() && !crate::rich_text::earlier() { template.hyperlink.clone() } else { instance.hyperlink.clone() }
}

/// `same_inherited_format` for a text whose paragraphs have the levels of their parents: they are its own, as `design::inherit` keeps them.
pub(crate) fn same_inherited_frame(template: &crate::model::TextFormat, instance: &crate::model::TextFormat) -> bool {
    let frame = |format: &crate::model::TextFormat| crate::model::TextFormat { paragraphs: Vec::new(), autofit: None, ..format.clone() };
    frame(template) == crate::model::TextFormat { hyperlink: compared_link(template, instance), ..frame(instance) }
}

pub(crate) fn same_inherited_format(template: &crate::model::TextFormat, instance: &crate::model::TextFormat) -> bool {
    // The scale with which PowerPoint fitted a text is that of the text and not a part of the style that it inherits.
    let mut normalized = crate::model::TextFormat { autofit: template.autofit, hyperlink: compared_link(template, instance), ..instance.clone() };
    if template.paragraphs.len() != normalized.paragraphs.len() { return false; }
    for (expected, actual) in template.paragraphs.iter().zip(&mut normalized.paragraphs) {
        if expected.runs.len() != actual.runs.len() { return false; }
        for (expected, actual) in expected.runs.iter().zip(&mut actual.runs) {
            if let (Some(before), Some(after)) = (&expected.field, &mut actual.field) {
                if before.kind == after.kind && supported_kind(&before.kind) {
                    after.id = before.id.clone();
                    actual.text = expected.text.clone();
                }
            }
        }
    }
    template == &normalized
}