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
    for (index, slide) in deck.slides.iter_mut().enumerate() {
        let layout = slide.layout_id.as_ref().and_then(|id| design.layouts.iter().find(|layout| &layout.id == id)).or_else(|| design.layouts.first()).ok_or_else(|| Error::Invalid("layout missing".into()))?;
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
            // A composed slide of a deck without this placeholder brought a number of its own: it takes the place the deck now gives numbers.
            let own = slide.elements.iter().position(|element| placeholder.kind == crate::model::PlaceholderKind::SlideNumber && matches!(element, Element::Text { format, .. } if !format.inherit_layout)
                && special(element).is_some_and(|other| other.kind == placeholder.kind && other.index == crate::preset_stages::NUMBER));
            if let (Some(position), Element::Text { id, format, .. }) = (own, &mut added) {
                *id = slide.elements[position].bounds().0.to_owned(); format.inherit_layout = crate::design::can_be_followed(template);
                slide.elements[position] = added;
                continue;
            }
            if let Element::Text { id, format, .. } = &mut added {
                if slide.elements.iter().any(|element| element.bounds().0 == id) {
                    *id = (1..=256).map(|number| format!("dynamic-field-{number}")).find(|id| !slide.elements.iter().any(|element| element.bounds().0 == id)).ok_or_else(|| Error::Limit("field element IDs exhausted".into()))?;
                }
                format.inherit_layout = crate::design::can_be_followed(template);
            }
            slide.elements.push(added);
        }
    }
    Ok(())
}

pub fn set_design_field(mut deck: crate::model::Deck, field: DesignField) -> Result<crate::model::Deck> {
    use crate::model::{Element, Placeholder, PlaceholderKind, TextFormat};
    parse_date(&field.reference_date)?; valid_text(&field.text, 4000)?;
    let mut design = deck.design.clone().unwrap_or_default();
    if !design.masters.iter().any(|master| master.id == field.master_id) { return Err(Error::Invalid("master not found".into())); }
    let (kind, label, native) = match field.kind { DesignFieldKind::SlideNumber => (PlaceholderKind::SlideNumber, "slide-number", Some("slidenum")), DesignFieldKind::Date => (PlaceholderKind::Date, "date", Some("datetime1")), DesignFieldKind::Footer => (PlaceholderKind::Footer, "footer", None) };
    // The words the footer of a preset had on each layout. A slide whose footer says something else, such as the source of a composed slide,
    // keeps it.
    let footers: std::collections::BTreeMap<String, String> = design.layouts.iter().filter(|_| kind == PlaceholderKind::Footer).filter_map(|layout| match furniture(&layout.elements, kind) {
        Some(template @ Element::Text { text, .. }) if from_preset(template) => Some((layout.id.clone(), text.clone())),
        _ => None,
    }).collect();
    let indices: std::collections::BTreeSet<_> = design.masters.iter().flat_map(|master| &master.elements).chain(design.layouts.iter().flat_map(|layout| &layout.elements)).filter_map(|element| match element { Element::Text { format, .. } => format.placeholder.as_ref().map(|placeholder| placeholder.index), _ => None }).collect();
    let target = if let Some(id) = &field.layout_id { &mut design.layouts.iter_mut().find(|layout| &layout.id == id && layout.master_id == field.master_id).ok_or_else(|| Error::Invalid("layout owner mismatch".into()))?.elements } else { &mut design.masters.iter_mut().find(|master| master.id == field.master_id).unwrap().elements };
    let position = furniture(target, kind).map(|element| element.bounds().0.to_owned()).and_then(|id| target.iter().position(|element| element.bounds().0 == id));
    let index = position.and_then(|position| special(&target[position]).map(|placeholder| placeholder.index)).or_else(|| (0..=255).find(|index| !indices.contains(index))).ok_or_else(|| Error::Limit("placeholder indices exhausted".into()))?;
    let scope = field.layout_id.as_deref().unwrap_or(&field.master_id);
    let id = position.map(|position| target[position].bounds().0.to_owned()).unwrap_or_else(|| format!("dynamic-{label}-{index}"));
    let dynamic = native.map(|kind| Field { id: instance_id(scope, &id, 0), kind: kind.into() });
    let text = if let Some(dynamic) = &dynamic { dynamic.cached_text(1, &field.reference_date)?.unwrap_or_default() } else { field.text };
    let width = f64::from(deck.width); let height = f64::from(deck.height);
    let (left, size) = match kind { PlaceholderKind::Date => (0.05, 0.25), PlaceholderKind::SlideNumber => (0.85, 0.10), _ => (0.32, 0.5) };
    let mut element = position.map(|position| target[position].clone()).unwrap_or_else(|| Element::Text { visual: None, id, x: width * left, y: height - 48.0, width: width * size, height: 32.0, text: String::new(), font_size: 16.0, color: "@dk1".into(), bold: false, format: TextFormat { font_family: Some("@minor".into()), placeholder: Some(Placeholder { kind, index }), ..Default::default() } });
    if element.visual().is_some_and(|visual| visual.locked) { return Err(Error::Unsupported("locked field template".into())); }
    if position.is_some() {
        set_value(&mut element, &text, native)?;
    } else if let Element::Text { text: content, format, .. } = &mut element {
        *content = text.clone();
        format.paragraphs = vec![crate::rich_text::RichParagraph { runs: vec![crate::rich_text::RichRun { text: text.clone(), style: Default::default(), field: dynamic }], ..Default::default() }];
    }
    if let Some(position) = position { target[position] = element; } else { target.push(element); }
    let layouts: std::collections::BTreeSet<_> = design.layouts.iter().filter(|layout| layout.master_id == field.master_id && field.layout_id.as_ref().is_none_or(|id| &layout.id == id)).map(|layout| layout.id.clone()).collect();
    // The layouts of a file number their placeholders otherwise than its master. What has a field already shows the right value.
    let files: std::collections::BTreeSet<_> = design.layouts.iter().filter(|layout| layout.source_id.is_some()).map(|layout| layout.id.clone()).collect();
    let counterpart = |layout: &str, element: &Element| special(element).is_some_and(|placeholder| placeholder.kind == kind && (placeholder.index == index || files.contains(layout) && !from_preset(element) && (native.is_none() || !has_fields(element))));
    for layout in design.layouts.iter_mut().filter(|layout| layouts.contains(&layout.id)) {
        for element in layout.elements.iter_mut().filter(|element| counterpart(&layout.id, element)) { set_value_on(&format!("layout {}", layout.id), element, &text, native)?; }
    }
    let default_layout = design.layouts.first().map(|layout| layout.id.as_str());
    for slide in deck.slides.iter_mut().filter(|slide| slide.layout_id.as_deref().or(default_layout).is_some_and(|id| layouts.contains(id))) {
        let layout = slide.layout_id.as_deref().or(default_layout).unwrap_or_default();
        let before = footers.get(layout);
        let bound = |element: &Element| counterpart(layout, element)
            && before.is_none_or(|before| matches!(element, Element::Text { text, .. } if text == before));
        for element in slide.elements.iter_mut().filter(|element| bound(element)) { set_value_on(&format!("slide {}", slide.id), element, &text, native)?; }
    }
    deck = crate::design::update_design_showing(deck, design, Some((kind, &layouts)))?;
    refresh(&deck, &field.reference_date)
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
        let id = slide.layout_id.as_ref().or_else(|| design.layouts.first().map(|layout| &layout.id));
        if let (Some(old), Some(new)) = (previous.layouts.iter().find(|layout| Some(&layout.id) == id), design.layouts.iter().find(|layout| Some(&layout.id) == id)) {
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