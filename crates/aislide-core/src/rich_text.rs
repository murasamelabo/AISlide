use crate::{model::{Bullet, Element, TextAlign, TextFormat, valid_color, valid_text}, Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RunStyle {
    #[serde(skip_serializing_if = "Option::is_none")] pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")] pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")] pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")] pub font_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")] pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub font_family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub baseline: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub highlight: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub alternative_language: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RichRun { pub text: String, pub style: RunStyle, #[serde(skip_serializing_if = "Option::is_none")] pub field: Option<crate::fields::Field> }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum Spacing { Percent(u32), Points(u32) }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabAlign { #[default] Left, Center, Right, Decimal }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabStop { pub position: i32, #[serde(default)] pub alignment: TabAlign }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RichParagraph {
    pub runs: Vec<RichRun>,
    #[serde(skip_serializing_if = "Option::is_none")] pub alignment: Option<TextAlign>,
    #[serde(skip_serializing_if = "Option::is_none")] pub bullet: Option<Bullet>,
    #[serde(skip_serializing_if = "Option::is_none")] pub bullet_character: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub numbering: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub number_start: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")] pub margin_left: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub indent: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub line_spacing: Option<Spacing>,
    #[serde(skip_serializing_if = "Option::is_none")] pub space_before: Option<Spacing>,
    #[serde(skip_serializing_if = "Option::is_none")] pub space_after: Option<Spacing>,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub tabs: Vec<TabStop>,
}

pub const NUMBERING: &[&str] = &["arabicPeriod", "arabicParenR", "arabicParenBoth", "arabicPlain", "alphaLcPeriod", "alphaUcPeriod", "alphaLcParenR", "alphaUcParenR", "romanLcPeriod", "romanUcPeriod"];

impl RunStyle {
    pub fn validate(&self) -> Result<()> {
        if self.font_size.is_some_and(|size| !size.is_finite() || !(1.0..=400.0).contains(&size)) { return Err(Error::Invalid("rich font size must be finite and in 1..400px".into())); }
        if let Some(color) = &self.color { valid_color(color)?; }
        if let Some(color) = &self.highlight { if color != "none" { valid_color(color)?; } }
        if let Some(family) = &self.font_family {
            valid_text(family, 100)?;
            if family.trim().is_empty() || family.chars().any(char::is_control) || (family.starts_with('@') && !["@major", "@minor"].contains(&family.as_str())) { return Err(Error::Invalid("invalid rich font family".into())); }
        }
        if self.baseline.is_some_and(|value| !(-100000..=100000).contains(&value)) { return Err(Error::Invalid("baseline must be in -100000..100000".into())); }
        for language in [&self.language, &self.alternative_language].into_iter().flatten() {
            if language.is_empty() || language.len() > 64 || !language.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') { return Err(Error::Invalid("invalid rich text language".into())); }
        }
        Ok(())
    }

    pub(crate) fn overlay(&mut self, style: &Self) {
        macro_rules! merge { ($($field:ident),*) => { $(if style.$field.is_some() { self.$field = style.$field.clone(); })* }; }
        merge!(bold, italic, underline, font_size, color, font_family, baseline, highlight, language, alternative_language);
    }

    pub(crate) fn frame(size: f64, color: &str, bold: bool, format: &TextFormat) -> Self {
        Self { bold: Some(bold), italic: Some(format.italic), underline: Some(format.underline), font_size: Some(size), color: Some(color.into()), font_family: Some(format.font_family.clone().unwrap_or_else(|| "@minor".into())), baseline: None, highlight: None, language: Some("ja-JP".into()), alternative_language: None }
    }

    pub(crate) fn same_frame_style(&self, other: &Self) -> bool {
        self.bold == other.bold && self.italic == other.italic && self.underline == other.underline
            && self.font_size == other.font_size && self.color == other.color && self.font_family == other.font_family
    }
}

pub fn plain_text(paragraphs: &[RichParagraph]) -> String {
    paragraphs.iter().map(|paragraph| paragraph.runs.iter().map(|run| run.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n")
}

pub(crate) fn paragraph_metrics(styles: &[RunStyle], fallback: f64, spacing: Option<Spacing>) -> (f64, f64) {
    let maximum = styles.iter().filter_map(|style| style.font_size).reduce(f64::max).unwrap_or(fallback);
    let height = match spacing.unwrap_or(Spacing::Percent(115000)) {
        Spacing::Percent(value) => maximum * value as f64 / 100000.0,
        Spacing::Points(value) => value as f64 / 75.0,
    };
    (maximum, height.max(maximum))
}

pub(crate) fn paragraph_indents(paragraph: &RichParagraph, format: &TextFormat, size: f64) -> (i32, i32) {
    let bullet = paragraph.bullet.unwrap_or(format.bullet) != Bullet::None;
    let margin = paragraph.margin_left.unwrap_or_else(|| if bullet { (size * 9525.0).round() as i32 } else { 0 });
    let indent = paragraph.indent.unwrap_or_else(|| if bullet { (-size * 0.7 * 9525.0).round() as i32 } else { 0 });
    (margin, indent)
}

pub(crate) fn paragraph_insets(paragraph: &RichParagraph, format: &TextFormat, size: f64) -> (f64, f64) {
    let (margin, indent) = paragraph_indents(paragraph, format, size);
    let margin = f64::from(margin) / 9525.0;
    let indent = f64::from(indent) / 9525.0;
    // A hanging first-line indent must not widen the continuation-line wrap area.
    (margin + indent.max(0.0), (margin + indent).max(0.0))
}

pub(crate) fn paragraph_runs(paragraph: &RichParagraph, format: &TextFormat, index: usize) -> Vec<RichRun> {
    let mut runs = paragraph.runs.clone();
    let bullet = paragraph.bullet.unwrap_or(format.bullet);
    if bullet != Bullet::None {
        let marker = if bullet == Bullet::Bullet {
            paragraph.bullet_character.clone().unwrap_or_else(|| "\u{2022}".into())
        } else {
            let number = paragraph.number_start.unwrap_or(1) + index as u32;
            match paragraph.numbering.as_deref() {
                Some("arabicParenR") => format!("{number})"),
                Some("arabicParenBoth") => format!("({number})"),
                Some("arabicPlain") => number.to_string(),
                _ => format!("{number}."),
            }
        };
        runs.insert(0, RichRun { text: format!("{marker} "), ..Default::default() });
    }
    runs
}

pub fn validate_paragraphs(paragraphs: &[RichParagraph]) -> Result<()> {
    validate_paragraphs_with_limit(paragraphs, 4000)
}

pub(crate) fn validate_paragraphs_with_limit(paragraphs: &[RichParagraph], limit: usize) -> Result<()> {
    if paragraphs.len() > 256 || paragraphs.iter().map(|paragraph| paragraph.runs.len()).sum::<usize>() > 4096 { return Err(Error::Limit("rich text exceeds 256 paragraphs or 4096 runs".into())); }
    let mut count = paragraphs.len().saturating_sub(1);
    let mut field_ids = std::collections::BTreeSet::new();
    for paragraph in paragraphs {
        if paragraph.level.is_some_and(|level| level > 8) || paragraph.margin_left.is_some_and(|value| !(0..=51_206_400).contains(&value)) || paragraph.indent.is_some_and(|value| !(-51_206_400..=51_206_400).contains(&value)) { return Err(Error::Invalid("invalid rich paragraph indentation".into())); }
        if paragraph.number_start.is_some_and(|value| !(1..=32767).contains(&value)) || paragraph.numbering.as_ref().is_some_and(|value| !NUMBERING.contains(&value.as_str())) { return Err(Error::Invalid("invalid rich paragraph numbering".into())); }
        if (paragraph.number_start.is_some() || paragraph.numbering.is_some()) && paragraph.bullet != Some(Bullet::Numbered) { return Err(Error::Invalid("numbering requires a numbered paragraph".into())); }
        if let Some(character) = &paragraph.bullet_character { valid_text(character, 1)?; if paragraph.bullet != Some(Bullet::Bullet) || character.chars().count() != 1 || character.chars().any(char::is_control) { return Err(Error::Invalid("invalid bullet character".into())); } }
        for spacing in [paragraph.line_spacing, paragraph.space_before, paragraph.space_after].into_iter().flatten() {
            if match spacing { Spacing::Percent(value) => value > 1_000_000, Spacing::Points(value) => value > 158400 } { return Err(Error::Invalid("rich paragraph spacing out of range".into())); }
        }
        if matches!(paragraph.line_spacing, Some(Spacing::Percent(0) | Spacing::Points(0))) { return Err(Error::Invalid("line spacing must be positive".into())); }
        if paragraph.tabs.len() > 32 || paragraph.tabs.iter().any(|tab| !(0..=51_206_400).contains(&tab.position)) || paragraph.tabs.windows(2).any(|pair| pair[0].position >= pair[1].position) { return Err(Error::Invalid("tab positions must be bounded and strictly increasing".into())); }
        for run in &paragraph.runs {
            if let Some(field) = &run.field { field.validate()?; if !field_ids.insert(crate::fields::parse_id(&field.id)?) { return Err(Error::Invalid("duplicate field UUID in text body".into())); } }
            valid_text(&run.text, limit)?;
            if run.text.contains(['\n', '\r']) { return Err(Error::Invalid("rich runs cannot contain paragraph separators".into())); }
            count += run.text.chars().count(); run.style.validate()?;
        }
    }
    if count > limit { return Err(Error::Limit(format!("rich text exceeds {limit} Unicode scalars"))); }
    Ok(())
}

pub(crate) fn deserialize_paragraphs<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Vec<RichParagraph>, D::Error> {
    let paragraphs = Vec::<RichParagraph>::deserialize(deserializer)?;
    validate_paragraphs(&paragraphs).map_err(serde::de::Error::custom)?;
    Ok(paragraphs)
}

pub fn validate_element(element: &Element) -> Result<()> {
    if let Element::Text { text, format, .. } | Element::Shape { text, format, .. } = element {
        validate_paragraphs(&format.paragraphs)?;
        if !format.paragraphs.is_empty() {
            let expected = plain_text(&format.paragraphs);
            if expected != *text {
                let preview: String = expected.chars().take(160).collect();
                let suffix = if expected.chars().count() > 160 { " (truncated)" } else { "" };
                return Err(Error::Invalid(format!("plain text must equal rich paragraph run texts joined with newline (\\n) between paragraphs; expected text {preview:?}{suffix}. Use set_rich_text to derive text from paragraphs")));
            }
        }
    }
    Ok(())
}

fn editable(element: &mut Element) -> Result<(&mut String, &mut TextFormat)> {
    match element {
        Element::Text { text, format, .. } | Element::Shape { text, format, .. } => Ok((text, format)),
        _ => Err(Error::Unsupported("rich text requires a text box or shape".into())),
    }
}

pub(crate) fn paragraphs(text: &str, format: &TextFormat) -> Vec<RichParagraph> {
    if !format.paragraphs.is_empty() { return format.paragraphs.clone(); }
    text.split('\n').map(|line| RichParagraph { runs: vec![RichRun { text: line.into(), style: RunStyle::default(), field: None }], ..Default::default() }).collect()
}

fn append(runs: &mut Vec<RichRun>, text: String, style: RunStyle) {
    if text.is_empty() { return; }
    if let Some(last) = runs.last_mut().filter(|last| last.field.is_none() && last.style == style) { last.text.push_str(&text); }
    else { runs.push(RichRun { text, style, field: None }); }
}

pub fn apply_range(mut element: Element, start: usize, end: usize, style: RunStyle) -> Result<Element> {
    validate_element(&element)?; style.validate()?;
    let (text, format) = editable(&mut element)?;
    if start > end || end > text.chars().count() { return Err(Error::Invalid("invalid Unicode scalar range".into())); }
    if start == end || style == RunStyle::default() { return Ok(element); }
    let mut result = paragraphs(text, format); let mut offset = 0;
    for paragraph in &mut result {
        let mut runs = Vec::new();
        for run in &paragraph.runs {
            let chars: Vec<_> = run.text.chars().collect();
            let left = start.saturating_sub(offset).min(chars.len());
            let right = end.saturating_sub(offset).min(chars.len());
            if run.field.is_some() {
                if right > left && (left != 0 || right != chars.len()) { return Err(Error::Unsupported("style ranges cannot split a dynamic field".into())); }
                let mut preserved = run.clone();
                if right > left { preserved.style.overlay(&style); }
                runs.push(preserved); offset += chars.len(); continue;
            }
            append(&mut runs, chars[..left].iter().collect(), run.style.clone());
            if right > left { let mut merged = run.style.clone(); merged.overlay(&style); append(&mut runs, chars[left..right].iter().collect(), merged); }
            append(&mut runs, chars[right.max(left)..].iter().collect(), run.style.clone());
            offset += chars.len();
        }
        if !runs.is_empty() { paragraph.runs = runs; }
        offset += 1;
    }
    format.paragraphs = result; format.inherit_layout = false;
    validate_element(&element)?;
    Ok(element)
}

pub fn replace_paragraphs(mut element: Element, mut paragraphs: Vec<RichParagraph>) -> Result<Element> {
    validate_element(&element)?;
    validate_paragraphs(&paragraphs)?;
    let had_fields = crate::fields::has_fields(&element);
    let (text, format) = editable(&mut element)?;
    if format.paragraphs == paragraphs && *text == plain_text(&paragraphs) { return Ok(element); }
    if had_fields || paragraphs.iter().flat_map(|paragraph| &paragraph.runs).any(|run| run.field.is_some()) {
        return Err(Error::Unsupported("use dedicated field operations to change dynamic field content".into()));
    }
    preserve_alternative_languages(&format.paragraphs, &mut paragraphs)?;
    *text = plain_text(&paragraphs);
    format.paragraphs = paragraphs;
    format.inherit_layout = false;
    validate_element(&element)?;
    Ok(element)
}

fn unique_alternative_language<'a>(mut values: impl Iterator<Item=Option<&'a str>>) -> Option<Option<&'a str>> {
    let first = values.next()?;
    values.all(|value|match (first,value) {
        (Some(first),Some(value))=>first.eq_ignore_ascii_case(value),
        (None,None)=>true,
        _=>false,
    }).then_some(first)
}

pub(crate) fn preserve_alternative_languages(previous: &[RichParagraph], paragraphs: &mut [RichParagraph]) -> Result<()> {
    for (index, paragraph) in paragraphs.iter_mut().enumerate() {
        let Some(previous) = previous.get(index) else { continue; };
        if paragraph == previous { continue; }
        if paragraph.runs.iter().all(|run| run.style.alternative_language.is_some()) { continue; }
        if let Some(language) = unique_alternative_language(previous.runs.iter().map(|run|run.style.alternative_language.as_deref())) {
            if let Some(language) = language {
                for run in &mut paragraph.runs { if run.style.alternative_language.is_none() { run.style.alternative_language = Some(language.into()); } }
            }
            continue;
        }
        if previous.runs.iter().any(|run|run.style.alternative_language.is_some()) {
            for run in &mut paragraph.runs {
                if run.style.alternative_language.is_some() { continue; }
                let alternative = run.style.language.as_deref().and_then(|language| unique_alternative_language(previous.runs.iter()
                    .filter(|old|old.style.language.as_deref().is_some_and(|old|old.eq_ignore_ascii_case(language)))
                    .map(|old|old.style.alternative_language.as_deref())));
                if let Some(alternative) = alternative {
                    run.style.alternative_language = alternative.map(str::to_owned);
                    continue;
                }
                let pairs: std::collections::BTreeSet<_> = previous.runs.iter().map(|old|(old.style.language.as_deref(),old.style.alternative_language.as_deref())).collect();
                let mut detail = pairs.iter().take(8).map(|(language,alternative)|format!("({}, {})",language.unwrap_or("<none>"),alternative.unwrap_or("<none>"))).collect::<Vec<_>>().join(", ");
                if pairs.len() > 8 { detail.push_str(&format!(", ... ({} more pairs)",pairs.len()-8)); }
                return Err(Error::Unsupported(format!("mixed native alternative languages require explicit alternative_language or a uniquely mapped language on replacement runs; previous (lang, altLang): {detail}")));
            }
            continue;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct StyleInheritanceWarning {
    pub paragraph_index: usize,
    pub start: usize,
    pub end: usize,
    pub inherited_style: RunStyle,
    pub message: String,
}

fn summarize_run_style(style: &RunStyle) -> String {
    let mut parts = Vec::new();
    if let Some(bold) = style.bold { parts.push(format!("bold={bold}")); }
    if let Some(italic) = style.italic { parts.push(format!("italic={italic}")); }
    if let Some(underline) = style.underline { parts.push(format!("underline={underline}")); }
    if let Some(color) = &style.color { parts.push(format!("color={color}")); }
    if let Some(size) = style.font_size { parts.push(format!("font_size={size}")); }
    if let Some(family) = &style.font_family { parts.push(format!("font_family={family}")); }
    if parts.is_empty() { "default".into() } else { parts.join(", ") }
}

/// Deterministic character-level LCS pairing between `old` and `new` slices.
/// Returns matched index pairs `(old_idx, new_idx)` in ascending order.
fn lcs_pairs(old: &[(char, RunStyle)], new: &[char]) -> Option<Vec<(usize, usize)>> {
    let (m, n) = (old.len(), new.len());
    if m == 0 || n == 0 { return Some(Vec::new()); }
    if m.saturating_mul(n) > 250_000 { return None; }
    let cols = n + 1;
    let mut dp = vec![0u32; (m + 1) * cols];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i * cols + j] = if old[i].0 == new[j] {
                dp[(i + 1) * cols + (j + 1)] + 1
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
            };
        }
    }
    let mut pairs = Vec::with_capacity(dp[0] as usize);
    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if old[i].0 == new[j] {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    Some(pairs)
}

fn uniform_style(slice: &[(char, RunStyle)]) -> Option<&RunStyle> {
    let first = &slice.first()?.1;
    slice.iter().all(|(_, style)| style == first).then_some(first)
}

fn replace_paragraph_line(paragraph: &RichParagraph, paragraph_index: usize, replacement: &str, warnings: &mut Vec<StyleInheritanceWarning>) -> RichParagraph {
    let mut out = paragraph.clone();
    let old_line: String = paragraph.runs.iter().map(|run| run.text.as_str()).collect();
    if old_line == replacement && !out.runs.is_empty() { return out; }
    let fallback = paragraph.runs.first().map(|run| run.style.clone()).unwrap_or_default();
    let after: Vec<_> = replacement.chars().collect();
    if after.is_empty() {
        out.runs = vec![RichRun { text: String::new(), style: fallback, field: None }];
        return out;
    }
    let before: Vec<_> = paragraph.runs.iter().flat_map(|run| run.text.chars().map(|character| (character, run.style.clone()))).collect();
    let prefix = before.iter().zip(&after).take_while(|((left, _), right)| left == *right).count();
    let suffix = before[prefix..].iter().rev().zip(after[prefix..].iter().rev()).take_while(|((left, _), right)| left == *right).count();
    let old_mid = &before[prefix..before.len() - suffix];
    let new_mid = &after[prefix..after.len() - suffix];
    out.runs.clear();
    for (character, style) in &before[..prefix] { append(&mut out.runs, character.to_string(), style.clone()); }

    let mut emit_segment = |out_runs: &mut Vec<RichRun>, o_start: usize, o_end: usize, n_start: usize, n_end: usize, last_style: Option<&RunStyle>, next_style: Option<&RunStyle>, diff_truncated: bool| {
        if n_start >= n_end { return; }
        let old_del = &old_mid[o_start..o_end];
        let text: String = new_mid[n_start..n_end].iter().collect();
        let (chosen, ambiguous) = if old_del.is_empty() {
            let style = last_style.or(next_style).cloned().unwrap_or_else(|| fallback.clone());
            (style, false)
        } else if let Some(single) = uniform_style(old_del) {
            (single.clone(), false)
        } else {
            let style = last_style.cloned().unwrap_or_else(|| old_del[0].1.clone());
            (style, true)
        };
        if ambiguous || (diff_truncated && !old_del.is_empty() && uniform_style(old_del).is_none()) {
            let abs_start = prefix + n_start;
            let abs_end = prefix + n_end;
            warnings.push(StyleInheritanceWarning {
                paragraph_index,
                start: abs_start,
                end: abs_end,
                inherited_style: chosen.clone(),
                message: format!(
                    "Paragraph {} characters [{}..{}) replaced text spanning multiple run styles; inherited style ({}) — use update_paragraphs for exact run boundaries",
                    paragraph_index, abs_start, abs_end, summarize_run_style(&chosen)
                ),
            });
        }
        append(out_runs, text, chosen);
    };

    if !new_mid.is_empty() {
        let mut last_style = prefix.checked_sub(1).and_then(|i| before.get(i)).map(|(_, s)| s.clone());
        let suffix_style = (suffix > 0).then(|| before[before.len() - suffix].1.clone());
        if let Some(pairs) = lcs_pairs(old_mid, new_mid) {
            let (mut o_cur, mut n_cur) = (0usize, 0usize);
            for (oi, ni) in pairs {
                emit_segment(&mut out.runs, o_cur, oi, n_cur, ni, last_style.as_ref(), Some(&old_mid[oi].1), false);
                append(&mut out.runs, old_mid[oi].0.to_string(), old_mid[oi].1.clone());
                last_style = Some(old_mid[oi].1.clone());
                o_cur = oi + 1;
                n_cur = ni + 1;
            }
            emit_segment(&mut out.runs, o_cur, old_mid.len(), n_cur, new_mid.len(), last_style.as_ref(), suffix_style.as_ref(), false);
        } else {
            emit_segment(&mut out.runs, 0, old_mid.len(), 0, new_mid.len(), last_style.as_ref(), suffix_style.as_ref(), true);
        }
    }
    for (character, style) in &before[before.len() - suffix..] { append(&mut out.runs, character.to_string(), style.clone()); }
    out
}

pub fn replace_text_content(element: Element, replacement: String) -> Result<Element> {
    Ok(replace_text_content_with_warnings(element, replacement)?.0)
}

pub fn replace_text_content_with_warnings(mut element: Element, replacement: String) -> Result<(Element, Vec<StyleInheritanceWarning>)> {
    validate_element(&element)?; valid_text(&replacement, 4000)?;
    if crate::fields::has_fields(&element) { return Ok((crate::fields::replace_body(element, replacement)?, Vec::new())); }
    let (text, format) = editable(&mut element)?;
    if *text == replacement { return Ok((element, Vec::new())); }
    if format.paragraphs.is_empty() { *text = replacement; return Ok((element, Vec::new())); }
    if replacement.contains('\r') { return Err(Error::Invalid("rich text uses LF paragraph separators".into())); }
    let mut warnings = Vec::new();
    let lines: Vec<_> = replacement.split('\n').collect();
    if lines.len() == format.paragraphs.len() {
        format.paragraphs = format.paragraphs.iter().enumerate().zip(&lines)
            .map(|((idx, paragraph), line)| replace_paragraph_line(paragraph, idx, line, &mut warnings))
            .collect();
        *text = replacement;
        validate_element(&element)?;
        return Ok((element, warnings));
    }
    let before: Vec<_> = text.chars().collect(); let after: Vec<_> = replacement.chars().collect();
    let prefix = before.iter().zip(&after).take_while(|(left, right)| left == right).count();
    let suffix = before[prefix..].iter().rev().zip(after[prefix..].iter().rev()).take_while(|(left, right)| left == right).count();
    let mut tokens = Vec::new();
    for (index, paragraph) in format.paragraphs.iter().enumerate() {
        let empty = paragraph.runs.first().map(|run| run.style.clone()).unwrap_or_default();
        if index > 0 { tokens.push(('\n', empty, index)); }
        for run in &paragraph.runs { for character in run.text.chars() { tokens.push((character, run.style.clone(), index)); } }
    }
    let start_paragraph = before[..prefix].iter().filter(|character| **character == '\n').count();
    let end_paragraph = before[..before.len() - suffix].iter().filter(|character| **character == '\n').count();
    let replaced_non_nl: Vec<(char, RunStyle)> = tokens[prefix..tokens.len() - suffix].iter().filter(|t| t.0 != '\n').map(|t| (t.0, t.1.clone())).collect();
    let first_inherited = prefix.checked_sub(1).and_then(|index| tokens.get(index)).filter(|token| token.0 != '\n')
        .or_else(|| tokens.get(prefix).filter(|token| token.0 != '\n' && token.2 == start_paragraph));
    let (first_style, multi_ambiguous) = if let Some(single) = uniform_style(&replaced_non_nl) {
        (single.clone(), false)
    } else {
        let style = first_inherited.map(|token| token.1.clone())
            .unwrap_or_else(|| format.paragraphs[start_paragraph].runs.first().map(|run| run.style.clone()).unwrap_or_default());
        (style, !replaced_non_nl.is_empty())
    };
    let middle = &after[prefix..after.len() - suffix];
    if multi_ambiguous && !middle.is_empty() {
        warnings.push(StyleInheritanceWarning {
            paragraph_index: start_paragraph,
            start: prefix,
            end: after.len() - suffix,
            inherited_style: first_style.clone(),
            message: format!(
                "Replaced text [{}..{}) spanned multiple run styles across paragraph change; inherited style ({}) — use update_paragraphs for exact run boundaries",
                prefix, after.len() - suffix, summarize_run_style(&first_style)
            ),
        });
    }
    let segments: Vec<&[char]> = middle.split(|character| *character == '\n').collect();
    let suffix_head = (suffix > 0).then(|| tokens.get(tokens.len() - suffix)).flatten().filter(|token| token.0 != '\n');
    let mut inserted = Vec::with_capacity(middle.len());
    for (offset, segment) in segments.iter().enumerate() {
        let (source, style) = if offset == 0 {
            (start_paragraph, first_style.clone())
        } else if offset + 1 == segments.len() && suffix_head.is_some() {
            let head = suffix_head.unwrap();
            (head.2, head.1.clone())
        } else {
            let source = (start_paragraph + offset).min(end_paragraph);
            let style = if source == start_paragraph { first_style.clone() } else { format.paragraphs[source].runs.first().map(|run| run.style.clone()).unwrap_or_default() };
            (source, style)
        };
        if offset > 0 { inserted.push(('\n', style.clone(), source)); }
        for character in *segment { inserted.push((*character, style.clone(), source)); }
    }
    let combined: Vec<_> = tokens[..prefix].iter().cloned().chain(inserted).chain(tokens[tokens.len() - suffix..].iter().cloned()).collect();
    let first_index = match combined.first() {
        Some((ch, _, source)) if *ch != '\n' => *source,
        Some(_) if prefix > 0 || !middle.is_empty() => 0,
        Some((_, _, next_source)) => next_source.saturating_sub(1),
        None => start_paragraph,
    };
    let mut paragraph = format.paragraphs[first_index].clone();
    let mut empty_style = paragraph.runs.first().map(|run| run.style.clone()).unwrap_or_else(|| first_style.clone()); paragraph.runs.clear();
    let mut result = Vec::new();
    for (index, (character, style, source)) in combined.iter().enumerate() {
        if *character == '\n' {
            if paragraph.runs.is_empty() { paragraph.runs.push(RichRun { text: String::new(), style: empty_style.clone(), field: None }); }
            result.push(paragraph);
            let next_source = combined.get(index + 1).filter(|token| token.0 != '\n').map(|token| token.2).unwrap_or(*source);
            paragraph = format.paragraphs[next_source].clone(); empty_style = paragraph.runs.first().map(|run| run.style.clone()).unwrap_or_else(|| style.clone()); paragraph.runs.clear();
        } else { append(&mut paragraph.runs, character.to_string(), style.clone()); }
    }
    if paragraph.runs.is_empty() { paragraph.runs.push(RichRun { text: String::new(), style: empty_style, field: None }); }
    result.push(paragraph); format.paragraphs = result; *text = replacement;
    validate_element(&element)?;
    Ok((element, warnings))
}