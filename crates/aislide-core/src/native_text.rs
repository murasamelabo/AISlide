//! Writes an edited text into the XML that it was read from, for a text that takes a part of its style from its parents (`text_styles`).
//!
//! `native_save::text_changes` writes the style of a text whole, as the model has it. That is right for a text that AISlide wrote, which
//! states its style whole. The model also holds what a text inherits, and written into the file that would come loose from the layout and
//! the master. Here a value is written only where the text and its parents together would show another one than the model has. What the
//! model does not have, such as kerning, capitals or an adjusted color, stays with the paragraphs and runs that have it, and a link or a
//! strike-through stays with its words (`text_origins`).

use crate::{autofit::Autofit, design::ColorMap, model::{Element, TextAlign, VerticalAlign}, native::{A, P, R, child}, native_save::{encode_scheme_colors, insert_child, set_attribute, start_end, xml_value_with_hyperlinks}, package::Package, pptx::parse, rich_text::{RunStyle, Spacing, TabAlign}, text_origins::{self, Origin}, text_styles::{self, Characters, Frame, Inherited, Level, Look, Marker, Paragraph, Parents, TextStyles}, Error, Result};
use roxmltree::Node;
use std::{collections::BTreeMap, ops::Range};

pub(crate) type Edits = Vec<(Range<usize>, String)>;

const PARAGRAPH: [&str; 17] = ["lnSpc", "spcBef", "spcAft", "buClrTx", "buClr", "buSzTx", "buSzPct", "buSzPts", "buFontTx", "buFont", "buNone", "buAutoNum", "buChar", "buBlip", "tabLst", "defRPr", "extLst"];
const CHARACTERS: [&str; 22] = ["ln", "noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill", "effectLst", "effectDag", "highlight", "uLnTx", "uLn", "uFillTx", "uFill", "latin", "ea", "cs", "sym", "hlinkClick", "hlinkMouseOver", "rtl", "extLst"];
static LIST: [&str; 11] = ["defPPr", "lvl1pPr", "lvl2pPr", "lvl3pPr", "lvl4pPr", "lvl5pPr", "lvl6pPr", "lvl7pPr", "lvl8pPr", "lvl9pPr", "extLst"];
const MARKERS: &[&str] = &["buNone", "buAutoNum", "buChar", "buBlip"];
const MARKER_FONTS: &[&str] = &["buFontTx", "buFont"];
const MARKER_COLORS: &[&str] = &["buClrTx", "buClr"];
const FITS: &[&str] = &["noAutofit", "normAutofit", "spAutoFit"];
const BODY: [&str; 8] = ["prstTxWarp", "noAutofit", "normAutofit", "spAutoFit", "scene3d", "sp3d", "flatTx", "extLst"];
const FILLS: &[&str] = &["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
/// Attributes that belong to the words of a run and not to their look, as its links do.
const WORDS: [&str; 2] = ["strike", "bmk"];

/// What the writer knows about the file around a text.
pub(crate) struct Surroundings<'a> {
    pub styles: &'a TextStyles,
    pub package: &'a Package,
    pub path: &'a str,
    /// The EMU of a pixel of the deck, across and down.
    pub scale: (f64, f64),
    /// The pixels of the page. A text that has its place from its layout ends at the edge of the page in the deck.
    pub page: (u32, u32),
    /// Whether the deck has what its texts inherit (`reading::Reading`). Where an earlier version read them without that, a value that is as
    /// this version read it is no edit, and stays as the file has it.
    pub styled: bool,
    /// Whether the part has another layout or master than in the file, or one that was edited. Then the text has other parents than those it was
    /// read with.
    pub moved: bool,
    /// The elements of the layout of a slide, or of the master of a layout, which give a placeholder its style.
    pub templates: &'a [Element],
}

/// Changes to one element: attributes, and children with those that stand for the same value.
#[derive(Default)]
pub(crate) struct Changes { pub attributes: Vec<(&'static str, Option<String>)>, pub children: Vec<(&'static [&'static str], Option<String>)> }

impl Changes { fn is_empty(&self) -> bool { self.attributes.is_empty() && self.children.is_empty() } }

/// The XML of `node`, or of a new element, with some of its attributes and children replaced. `order` is that of the children in the schema.
fn element(xml: &str, declaration: &str, node: Option<Node<'_, '_>>, name: &str, order: &[&str], changes: Changes) -> Result<String> {
    let (mut tag, qualified, mut children) = match node {
        None => (format!("<a:{name}{}", declaration), format!("a:{name}"), Vec::new()),
        Some(node) => {
            let from = node.range().start;
            let raw = &xml[from..start_end(xml, node)?];
            let mut tag = raw.strip_suffix('/').unwrap_or(raw).to_owned();
            let mut changed: Vec<_> = node.attributes().filter(|attribute| attribute.namespace().is_none()).filter_map(|attribute| {
                let (_, value) = changes.attributes.iter().find(|(name, _)| *name == attribute.name())?;
                Some((attribute.range(), value.as_ref().map(|value| format!("{}=\"{}\"", attribute.name(), quick_xml::escape::escape(value))).unwrap_or_default()))
            }).collect();
            changed.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
            for (range, value) in changed {
                // The space before an attribute goes with it.
                let start = if value.is_empty() { tag[..range.start - from].trim_end().len() } else { range.start - from };
                tag.replace_range(start..range.end - from, &value);
            }
            let old = tag[1..].split([' ', '\t', '\r', '\n']).next().unwrap_or_default().to_owned();
            let qualified = match old.rsplit_once(':') { Some((prefix, _)) => format!("{prefix}:{name}"), None => name.to_owned() };
            tag.replace_range(1..1 + old.len(), &qualified);
            (tag, qualified, node.children().filter(|node| node.is_element()).map(|node| (node.tag_name().name().to_owned(), xml[node.range()].to_owned())).collect())
        }
    };
    for (name, value) in &changes.attributes {
        if let Some(value) = value { if node.is_none_or(|node| node.attribute(*name).is_none()) { tag.push_str(&format!(" {name}=\"{}\"", quick_xml::escape::escape(value))); } }
    }
    let rank = |name: &str| order.iter().position(|entry| *entry == name);
    for (names, value) in changes.children {
        children.retain(|(name, _): &(String, String)| !names.contains(&name.as_str()));
        let Some(value) = value else { continue };
        let name = value[1..].split([' ', '/', '>']).next().unwrap_or_default().rsplit(':').next().unwrap_or_default().to_owned();
        let position = children.iter().position(|(other, _)| rank(other) > rank(&name)).unwrap_or(children.len());
        children.insert(position, (name, value));
    }
    Ok(if children.is_empty() { format!("{}/>", tag.trim_end()) } else { format!("{}>{}</{qualified}>", tag.trim_end(), children.into_iter().map(|(_, value)| value).collect::<String>()) })
}

/// `node` with these changes.
pub(crate) fn rebuilt(xml: &str, node: Node<'_, '_>, name: &str, order: &[&str], changes: Changes) -> Result<String> { element(xml, "", Some(node), name, order, changes) }

/// A new element with these attributes and children.
pub(crate) fn composed(name: &str, order: &[&str], changes: Changes) -> Result<String> { element("", &format!(" xmlns:a=\"{A}\""), None, name, order, changes) }

/// What characters take when they state nothing: in the file, after the edit, and after it without the style that their paragraph states for
/// them (`a:pPr/a:defRPr`). AISlide reads that one, but it is not certain that PowerPoint does, so a run has to be right with it and without it.
struct Above { before: Characters, now: Characters, bare: Characters }

impl Above {
    fn of(before: &Characters, now: &Characters) -> Self { Self { before: before.clone(), now: now.clone(), bare: now.clone() } }
}

/// `style` with the new style of the text element where `own` states the old one.
fn followed(own: &RunStyle, mut style: RunStyle, was: &RunStyle, want: &RunStyle) -> RunStyle {
    macro_rules! follow { ($($field:ident),*) => { $(if own.$field.is_some() && own.$field == was.$field && was.$field != want.$field { style.$field = want.$field.clone(); })* }; }
    follow!(bold, italic, underline, font_size, color, font_family);
    style
}

/// The runs between two line breaks of a paragraph, with their text. A paragraph without a line break is one piece. The model also starts a
/// new line at a line feed within a run, which then is the `line_break` and has a part of its text in both pieces.
struct Piece<'a, 'input> { paragraph: Option<Node<'a, 'input>>, runs: Vec<(Node<'a, 'input>, String)>, line_break: Option<Node<'a, 'input>>, of: usize, whole: bool }

fn pieces<'a, 'input>(body: Node<'a, 'input>) -> Vec<Piece<'a, 'input>> {
    let mut result = Vec::new();
    for (of, node) in body.children().filter(|node| node.has_tag_name((A, "p"))).enumerate() {
        let first = result.len();
        let piece = || Piece { paragraph: Some(node), runs: Vec::new(), line_break: None, of, whole: true };
        let mut current = piece();
        for part in node.children() {
            if part.has_tag_name((A, "br")) {
                current.line_break = Some(part);
                result.push(std::mem::replace(&mut current, piece()));
            } else if part.has_tag_name((A, "r")) || part.has_tag_name((A, "fld")) {
                let text: String = part.children().filter(|node| node.has_tag_name((A, "t"))).filter_map(|node| node.text()).collect();
                for (index, line) in text.split('\n').enumerate() {
                    if index > 0 {
                        current.line_break = Some(part);
                        result.push(std::mem::replace(&mut current, piece()));
                    }
                    current.runs.push((part, line.to_owned()));
                }
            }
        }
        result.push(current);
        if result.len() > first + 1 { for piece in &mut result[first..] { piece.whole = false; } }
    }
    result
}

/// Which text `patch` is asked for: one that it takes itself (`takes`), one that `native_save` has refused because it would lose what PowerPoint has
/// given it, or such a text in a cell of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way { Taken, Refused, Cell }

struct Writer<'a> {
    xml: &'a str,
    styled: bool,
    /// Whether the text is in a cell. That takes more from its table than the model has, so a value that changed is always written.
    cell: bool,
    /// Whether the text goes on stating what it states where it could inherit the same, as every text that AISlide writes on a master of its own.
    /// Without the size in its list style the reader would take that of its words for that of its frame.
    states: bool,
    /// Whether the text has the parents that it was read with. Then a value that did not change is right as it is, even where a parent
    /// changed: the text follows its layout.
    same_parents: bool,
    /// What the paragraphs of the text take from its list style and its parents, in the file and after the edit.
    before: Parents,
    parents: Parents,
    /// Whether the model has the line breaks of the text (`RichParagraph::continued`). Otherwise each line was a paragraph for it.
    broken: bool,
    /// The declaration of the prefix of new elements, where the file does not have it.
    declaration: String,
    /// The relationship of the hyperlink of the text, where it changed.
    link: Option<Option<String>>,
    /// The hyperlink of a text that has one as a whole, as the model has it, where it did not change.
    whole_link: Option<String>,
}

impl Writer<'_> {
    /// `node` with changes and everything else as the file has it, or a new element. `name` is its name without the prefix.
    fn element(&self, node: Option<Node<'_, '_>>, name: &str, order: &[&str], changes: Changes) -> Result<String> { element(self.xml, &self.declaration, node, name, order, changes) }

    /// The changes of an element of the file as edits of its parts, so that another edit may change the rest of it.
    fn change(&self, node: Node<'_, '_>, order: &[&str], changes: Changes, edits: &mut Edits) -> Result<()> {
        for (name, value) in changes.attributes {
            let own = node.attributes().find(|attribute| attribute.namespace().is_none() && attribute.name() == name);
            match (value, own) {
                (Some(value), _) => set_attribute(self.xml, node, name, &value, edits)?,
                (None, Some(attribute)) => edits.push((self.xml[..attribute.range().start].trim_end().len()..attribute.range().end, String::new())),
                (None, None) => {}
            }
        }
        let rank = |name: &str| order.iter().position(|entry| *entry == name);
        for (names, value) in changes.children {
            let mut old = node.children().filter(|node| node.is_element() && names.contains(&node.tag_name().name())).map(|node| node.range());
            match (old.next(), value) {
                (Some(range), value) => { edits.push((range, value.unwrap_or_default())); edits.extend(old.map(|range| (range, String::new()))); }
                (None, Some(value)) => {
                    let place = names.iter().filter_map(|name| rank(name)).max();
                    let before = node.children().find(|node| node.is_element() && rank(node.tag_name().name()) > place);
                    insert_child(self.xml, node, &value, before, edits)?;
                }
                (None, None) => {}
            }
        }
        Ok(())
    }

    fn spacing(&self, name: &str, value: Spacing) -> String {
        let (kind, value) = match value { Spacing::Percent(value) => ("spcPct", value), Spacing::Points(value) => ("spcPts", value) };
        format!("<a:{name}{}><a:{kind} val=\"{value}\"/></a:{name}>", self.declaration)
    }

    fn color(&self, name: &str, color: &str) -> Result<String> {
        let value = match color.strip_prefix('@') { Some(slot) => format!("<a:schemeClr val=\"{slot}\"/>"), None => format!("<a:srgbClr val=\"{color}\"/>") };
        // The slot of the theme gets its name in the color map of the part.
        let encoded = encode_scheme_colors(format!("<a:{name} xmlns:a=\"{A}\">{value}</a:{name}>"), ColorMap::scoped())?;
        Ok(if self.declaration.is_empty() { encoded.replacen(&format!(" xmlns:a=\"{A}\""), "", 1) } else { encoded })
    }

    /// Whether a value is right as the file has it: it did not change, and neither did the place that it comes from. `same` tells that the
    /// paragraph has its old level.
    fn kept(&self, same: bool, unchanged: bool, stated: bool, parent_unchanged: bool) -> bool {
        unchanged && (stated || parent_unchanged) && (same && self.same_parents || !self.styled)
    }

    /// Whether a value has to be written (`Some(true)`), has to go so that the text inherits it (`Some(false)`), or is right as it is. `shown` and
    /// `inherited` are all the values that the text may show and inherit (`Above`).
    fn decide<T: PartialEq>(&self, kept: bool, want: &T, shown: &[&T], inherited: &[&T], stated: bool) -> Option<bool> {
        let all = |values: &[&T]| values.iter().all(|value| *value == want);
        if kept || !self.cell && all(shown) { None } else { Some(self.states || !(stated && all(inherited))) }
    }

    /// Whether a text that did not change needs no new values. On another layout it does, for what it had from the old one.
    fn settled(&self) -> bool { self.same_parents || !self.styled }

    /// What belongs to the words of a run and not to their look. The model has none of it, but for a link of the whole text.
    fn marks(&self, node: Node<'_, '_>) -> String {
        let Some(node) = child(node, A, "rPr") else { return String::new() };
        let attributes = WORDS.into_iter().filter_map(|name| node.attribute(name).filter(|value| *value != "noStrike"));
        let links = node.children().filter(|node| node.has_tag_name((A, "hlinkMouseOver")) || node.has_tag_name((A, "hlinkClick")) && self.whole_link.is_none() && self.link.is_none()).map(|node| &self.xml[node.range()]);
        attributes.chain(links).collect::<Vec<_>>().join(" ")
    }

    /// `own` is what the paragraph states, `before` and `parent` what its level inherits in the file and after the edit.
    fn paragraph_changes(&self, same: bool, own: &Level, before: &Level, parent: &Level, was: &Look, want: &Look) -> Result<Changes> {
        let shown = own.clone().or(parent).look();
        let inherited = parent.look();
        let before = before.look();
        let mut changes = Changes::default();
        if let Some(write) = self.decide(self.kept(same, was.alignment == want.alignment, own.alignment.is_some(), before.alignment == inherited.alignment), &want.alignment, &[&shown.alignment], &[&inherited.alignment], own.alignment.is_some()) {
            changes.attributes.push(("algn", write.then(|| match want.alignment { TextAlign::Left => "l", TextAlign::Center => "ctr", TextAlign::Right => "r", TextAlign::Justify => "just" }.into())));
        }
        for (name, was, want, shown, before, inherited, stated) in [("marL", was.margin, want.margin, shown.margin, before.margin, inherited.margin, own.margin.is_some()), ("indent", was.indent, want.indent, shown.indent, before.indent, inherited.indent, own.indent.is_some())] {
            let want = [shown, inherited].into_iter().find(|value| text_styles::same_length(*value, want)).unwrap_or(want);
            if let Some(write) = self.decide(self.kept(same, was == want, stated, before == inherited), &want, &[&shown], &[&inherited], stated) { changes.attributes.push((name, write.then(|| want.to_string()))); }
        }
        if !self.kept(same, was.line == want.line, own.line.is_some(), before.line == inherited.line) {
            match want.line {
                Some(line) if shown.line != Some(line) => changes.children.push((&["lnSpc"], (self.states || own.line.is_none() || inherited.line != Some(line)).then(|| self.spacing("lnSpc", line)))),
                // The model draws a line spacing that nobody states as 115%.
                None if shown.line.is_some_and(|line| line != Spacing::Percent(115000)) => {
                    let above = inherited.line.is_some_and(|line| line != Spacing::Percent(115000));
                    changes.children.push((&["lnSpc"], above.then(|| self.spacing("lnSpc", Spacing::Percent(115000)))));
                }
                _ => {}
            }
        }
        for (name, names, was, want, shown, before, inherited, stated) in [
            ("spcBef", &["spcBef"][..], was.before, want.before, shown.before, before.before, inherited.before, own.before.is_some()),
            ("spcAft", &["spcAft"][..], was.after, want.after, shown.after, before.after, inherited.after, own.after.is_some()),
        ] {
            let want = [shown, inherited].into_iter().find(|value| text_styles::same_spacing(*value, want)).unwrap_or(want);
            if let Some(write) = self.decide(self.kept(same, was == want, stated, before == inherited), &want, &[&shown], &[&inherited], stated) { changes.children.push((names, write.then(|| self.spacing(name, want.unwrap_or(Spacing::Points(0)))))); }
        }
        if let Some(write) = self.decide(self.kept(same, was.marker == want.marker, own.states_marker(), before.marker == inherited.marker), &want.marker, &[&shown.marker], &[&inherited.marker], own.states_marker()) {
            let symbols = own.clone().or(parent).symbol_font().is_some();
            // A number and a character of the model would show as a symbol in a symbol font.
            if write && symbols && want.marker != Marker::None { changes.children.push((MARKER_FONTS, Some(format!("<a:buFontTx{}/>", self.declaration)))); }
            else if !write && own.symbol_font().is_some() { changes.children.push((MARKER_FONTS, None)); }
            changes.children.push((MARKERS, write.then(|| match &want.marker {
                Marker::None => format!("<a:buNone{}/>", self.declaration),
                Marker::Character(character) => format!("<a:buChar{} char=\"{}\"/>", self.declaration, quick_xml::escape::escape(character)),
                Marker::Number { numbering, start } => format!("<a:buAutoNum{} type=\"{numbering}\"{}/>", self.declaration, if *start == 1 { String::new() } else { format!(" startAt=\"{start}\"") }),
            })));
        }
        // Without a bullet its color shows nowhere.
        if want.marker != Marker::None {
            let (unchanged, stated) = (was.marker != Marker::None && was.marker_color == want.marker_color, own.states_marker_color());
            if let Some(write) = self.decide(self.kept(same, unchanged, stated, before.marker_color == inherited.marker_color), &want.marker_color, &[&shown.marker_color], &[&inherited.marker_color], stated) {
                changes.children.push((MARKER_COLORS, write.then(|| match &want.marker_color { Some(color) => self.color("buClr", color), None => Ok(format!("<a:buClrTx{}/>", self.declaration)) }).transpose()?));
            }
        }
        if let Some(write) = self.decide(self.kept(same, was.tabs == want.tabs, own.tabs.is_some(), before.tabs == inherited.tabs), &want.tabs, &[&shown.tabs], &[&inherited.tabs], own.tabs.is_some()) {
            changes.children.push((&["tabLst"], (write && !want.tabs.is_empty()).then(|| format!("<a:tabLst{}>{}</a:tabLst>", self.declaration, want.tabs.iter().map(|tab| {
                format!("<a:tab pos=\"{}\" algn=\"{}\"/>", tab.position, match tab.alignment { TabAlign::Left => "l", TabAlign::Center => "ctr", TabAlign::Right => "r", TabAlign::Decimal => "dec" })
            }).collect::<String>()))));
        }
        Ok(changes)
    }

    fn character_changes(&self, same: bool, own: &Characters, above: &Above, was: &RunStyle, want: &RunStyle) -> Result<Changes> {
        let [shown, alone] = [&above.now, &above.bare].map(|above| own.clone().or(above).complete());
        let [before, now, bare] = [&above.before, &above.now, &above.bare].map(Characters::complete);
        let mut changes = Changes::default();
        macro_rules! decided { ($field:ident) => {
            self.decide(self.kept(same, was.$field == want.$field, own.style.$field.is_some(), before.$field == now.$field), &want.$field, &[&shown.$field, &alone.$field], &[&now.$field, &bare.$field], own.style.$field.is_some())
        }; }
        macro_rules! attribute { ($name:literal, $field:ident, $value:expr) => { if let Some(write) = decided!($field) { changes.attributes.push(($name, write.then($value))); } }; }
        // Text without a language is Japanese in the model. The file may know better.
        for (name, was, want, shown) in [("lang", &was.language, &want.language, &own.style.language), ("altLang", &was.alternative_language, &want.alternative_language, &own.style.alternative_language)] {
            if want.is_some() && want != shown && !self.kept(same, was == want, true, true) { changes.attributes.push((name, want.clone())); }
        }
        attribute!("sz", font_size, || (want.font_size.unwrap_or_default() * 75.0).round().to_string());
        attribute!("b", bold, || if want.bold == Some(true) { "1" } else { "0" }.into());
        attribute!("i", italic, || if want.italic == Some(true) { "1" } else { "0" }.into());
        attribute!("u", underline, || if want.underline == Some(true) { "sng" } else { "none" }.into());
        attribute!("baseline", baseline, || want.baseline.unwrap_or(0).to_string());
        // The case of the digits of a color says nothing.
        let digits = |style: &RunStyle| style.color.as_ref().map(|color| if color.starts_with('@') { color.clone() } else { color.to_ascii_uppercase() });
        let kept = self.kept(same, digits(was) == digits(want), own.style.color.is_some(), digits(&before) == digits(&now));
        if let Some(write) = self.decide(kept, &digits(want), &[&digits(&shown), &digits(&alone)], &[&digits(&now), &digits(&bare)], own.style.color.is_some()) {
            changes.children.push((FILLS, write.then(|| self.color("solidFill", want.color.as_deref().unwrap_or("@dk1"))).transpose()?));
        }
        if let Some(write) = decided!(highlight) {
            changes.children.push((&["highlight"], want.highlight.as_deref().filter(|_| write).map(|color| self.color("highlight", color)).transpose()?));
        }
        if let Some(write) = decided!(font_family) {
            let fonts = match want.font_family.as_deref() { Some("@major") => ["+mj-lt", "+mj-ea", "+mj-cs"], None | Some("@minor") => ["+mn-lt", "+mn-ea", "+mn-cs"], Some(family) => [family; 3] };
            for ((names, name), font) in [(&["latin"][..], "latin"), (&["ea"][..], "ea"), (&["cs"][..], "cs")].into_iter().zip(fonts) {
                changes.children.push((names, write.then(|| format!("<a:{name}{} typeface=\"{}\"/>", self.declaration, quick_xml::escape::escape(font)))));
            }
        }
        Ok(changes)
    }

    /// The properties of a paragraph and what its characters take. `joined` is a paragraph with line breaks that keeps its look.
    fn paragraph_properties(&self, piece: &Piece<'_, '_>, joined: bool, was: &Paragraph, want: &Paragraph) -> Result<(String, Above)> {
        let node = piece.paragraph.and_then(|node| child(node, A, "pPr"));
        let own = node.map(text_styles::level).unwrap_or_default();
        let level = usize::from(want.level);
        let (before, parent) = (&self.before.levels[level], &self.parents.levels[level]);
        // A line behind a line break showed as a part of its paragraph, and becomes one of its own here.
        let mut changes = if joined && self.settled() { Changes::default() } else { self.paragraph_changes(want.level == was.level && (piece.whole || self.broken && !was.continued), &own, before, parent, &was.look, &want.look)? };
        if node.and_then(|node| node.attribute("lvl")).unwrap_or("0") != want.level.to_string() { changes.attributes.push(("lvl", (want.level > 0).then(|| want.level.to_string()))); }
        let mut above = Above { before: own.run.clone().or(&before.run), now: own.run.clone().or(&parent.run), bare: parent.run.clone() };
        if let Some(node) = node.and_then(|node| child(node, A, "defRPr")) {
            let style = above.before.complete();
            let next = followed(&own.run.style, style.clone(), &was.look.run, &want.look.run);
            let characters = self.character_changes(true, &own.run, &Above::of(&before.run, &parent.run), &style, &next)?;
            if !characters.is_empty() { changes.children.push((&["defRPr"], Some(self.element(Some(node), "defRPr", &CHARACTERS, characters)?))); }
            above.now = own.run.clone().changed(&style, &next).or(&parent.run);
        }
        if changes.is_empty() { return Ok((node.map(|node| self.xml[node.range()].to_owned()).unwrap_or_default(), above)); }
        let properties = self.element(node, "pPr", &PARAGRAPH, changes)?;
        // Nothing is left where the paragraph now takes everything from its parents.
        Ok((if properties.ends_with("/>") && !properties.contains('=') { String::new() } else { properties }, above))
    }

    /// `new` tells that the text has no XML yet: then its runs say that they are Japanese, as every text does that AISlide writes. `words` is
    /// that of `Origin`, and `marks` stands for those of the proofing (`proofed`).
    #[allow(clippy::too_many_arguments)]
    fn run_properties(&self, node: Option<Node<'_, '_>>, name: &str, new: bool, same: bool, above: &Above, was: &RunStyle, want: &RunStyle, words: bool, marks: bool) -> Result<String> {
        let own = node.map(text_styles::characters).unwrap_or_default();
        let mut changes = self.character_changes(same, &own, above, was, want)?;
        if new && !changes.attributes.iter().any(|(name, _)| *name == "lang") { changes.attributes.insert(0, ("lang", Some("ja-JP".into()))); }
        if !marks { changes.attributes.extend(proofing(node)); }
        if name == "endParaRPr" { if node.is_some_and(|node| child(node, A, "hlinkClick").is_some()) { changes.children.push((&["hlinkClick"], None)); } }
        else if let Some(link) = &self.link { changes.children.push((&["hlinkClick"], link.as_ref().map(|id| format!("<a:hlinkClick{} xmlns:r=\"{R}\" r:id=\"{}\"/>", self.declaration, quick_xml::escape::escape(id))))); }
        else if let Some(link) = &self.whole_link { if node.is_none_or(|node| child(node, A, "hlinkClick").is_none()) { changes.children.push((&["hlinkClick"], Some(link.clone()))); } }
        else if !words && node.is_some_and(|node| child(node, A, "hlinkClick").is_some()) { changes.children.push((&["hlinkClick"], None)); }
        if let Some(node) = node.filter(|_| !words) {
            changes.attributes.extend(WORDS.into_iter().filter(|name| node.attribute(*name).is_some_and(|value| value != "noStrike")).map(|name| (name, None)));
            if child(node, A, "hlinkMouseOver").is_some() { changes.children.push((&["hlinkMouseOver"], None)); }
        }
        if changes.is_empty() {
            let Some(node) = node else { return Ok(String::new()) };
            if node.tag_name().name() == name { return Ok(self.xml[node.range()].to_owned()); }
        }
        self.element(node, name, &CHARACTERS, changes)
    }

    /// The runs of a paragraph with fields: those of the file one by one, the empty ones included, for its words did not change. A field that is a word for the
    /// model (`fields::known`) stays one.
    fn field_runs(&self, piece: &Piece<'_, '_>, above: &Above, was: &Paragraph, want: &Paragraph, marks: bool) -> Result<String> {
        let mut result = String::new();
        for (index, run) in want.runs.iter().enumerate() {
            if run.text.is_empty() && run.field.is_none() && piece.runs.is_empty() { continue; }
            let base = index.min(piece.runs.len().saturating_sub(1));
            let node = piece.runs.get(base).map(|(node, _)| *node);
            let properties = node.and_then(|node| child(node, A, "rPr")).or_else(|| if node.is_none() { piece.paragraph.and_then(|node| child(node, A, "endParaRPr")) } else { None });
            let before = was.runs.get(base).filter(|_| was.runs.len() == piece.runs.len()).or_else(|| was.runs.first()).map(|run| &run.style).unwrap_or(&was.look.run);
            let properties = self.run_properties(properties, "rPr", piece.paragraph.is_none(), want.level == was.level, above, before, &run.style, true, marks)?;
            let content = match node.and_then(|node| child(node, A, "t")).filter(|node| node.text().unwrap_or_default() == run.text) {
                Some(text) => self.xml[text.range()].to_owned(),
                None => format!("<a:t{}>{}</a:t>", self.declaration, quick_xml::escape::escape(run.text.as_str())),
            };
            result.push_str(&match (&run.field, node.filter(|node| node.has_tag_name((A, "fld")))) {
                (_, Some(node)) => self.field(node, properties, content)?,
                (Some(field), None) => format!("<a:fld{} id=\"{}\" type=\"{}\">{properties}{content}</a:fld>", self.declaration, quick_xml::escape::escape(&field.id), quick_xml::escape::escape(&field.kind)),
                (None, None) => format!("<a:r{}>{properties}{content}</a:r>", self.declaration),
            });
        }
        Ok(result)
    }

    /// A field of the file with these properties and this value.
    fn field(&self, node: Node<'_, '_>, properties: String, content: String) -> Result<String> {
        self.element(Some(node), "fld", &["rPr", "pPr", "t"], Changes { children: vec![(&["rPr"], (!properties.is_empty()).then_some(properties)), (&["t"], Some(content))], ..Default::default() })
    }

    /// The runs of a paragraph, each made from the run of the file that its words come from. `line` is `words` of `Source`: a new line has the
    /// look of the runs at the same places. The model does not know every date and number of a file, and one that it takes for a word stays what it is.
    #[allow(clippy::too_many_arguments)]
    fn runs(&self, piece: &Piece<'_, '_>, above: &Above, was: &Paragraph, want: &Paragraph, line: bool, marks: bool) -> Result<String> {
        if want.runs.iter().any(|run| run.field.is_some()) { return self.field_runs(piece, above, was, want, marks); }
        let old: Vec<&str> = piece.runs.iter().map(|(_, text)| text.as_str()).collect();
        let new: Vec<&str> = want.runs.iter().map(|run| run.text.as_str()).collect();
        let mut origins = if line { text_origins::characters(&old, &piece.runs.iter().map(|(node, _)| self.marks(*node)).collect::<Vec<_>>(), &new) } else {
            new.iter().enumerate().flat_map(|(run, text)| text.chars().map(move |_| Origin { run, words: false })).map(|origin| Origin { run: origin.run.min(old.len().saturating_sub(1)), ..origin }).collect()
        }.into_iter();
        let field = |run: usize| piece.runs.get(run).map(|(node, _)| *node).filter(|node| node.has_tag_name((A, "fld")));
        let properties = |run: usize, style: &RunStyle, words: bool| {
            // Without a run of its own, a paragraph has the style of its end.
            let node = piece.runs.get(run).map(|(node, _)| *node);
            let own = node.and_then(|node| child(node, A, "rPr")).or_else(|| if node.is_none() { piece.paragraph.and_then(|node| child(node, A, "endParaRPr")) } else { None });
            let before = was.runs.get(run).filter(|_| was.runs.len() == old.len()).or_else(|| was.runs.first()).map(|run| &run.style).unwrap_or(&was.look.run);
            self.run_properties(own, "rPr", piece.paragraph.is_none(), want.level == was.level, above, before, style, words, marks)
        };
        // Each date and number is written once. One without a value has no words that it could come with, and stays behind the run that it follows.
        let (blank, mut open): (Vec<usize>, Vec<usize>) = (0..old.len()).filter(|run| field(*run).is_some()).partition(|run| old[*run].is_empty());
        let mut blank = blank.into_iter().peekable();
        let mut result = String::new();
        for run in &want.runs {
            let mut parts: Vec<(Origin, String)> = Vec::new();
            for (character, origin) in run.text.chars().zip(&mut origins) {
                match parts.last_mut().filter(|(last, _)| *last == origin) { Some((_, text)) => text.push(character), None => parts.push((origin, character.into())) }
            }
            // The model has one run where the file has several. They stay apart where the file has more for one of them than the model.
            let mut written: Vec<(String, String, Option<Range<usize>>, Option<Node<'_, '_>>)> = Vec::new();
            for (origin, text) in parts {
                while let Some(before) = blank.next_if(|before| *before < origin.run) { written.push((properties(before, &run.style, false)?, String::new(), None, field(before))); }
                let kept = piece.runs.get(origin.run).and_then(|(node, _)| child(*node, A, "t")).filter(|node| node.text() == Some(text.as_str())).map(|node| node.range());
                let whole = open.iter().position(|run| *run == origin.run).filter(|_| old[origin.run] == text);
                let field = whole.and_then(|place| field(open.remove(place)));
                let properties = properties(origin.run, &run.style, origin.words)?;
                match written.last_mut().filter(|(last, _, _, other)| *last == properties && field.is_none() && other.is_none()) { Some((_, before, kept, _)) => { before.push_str(&text); *kept = None; } None => written.push((properties, text, kept, field)) }
            }
            for (properties, text, kept, field) in written {
                let content = match kept { Some(range) => self.xml[range].to_owned(), None => format!("<a:t{}>{}</a:t>", self.declaration, quick_xml::escape::escape(text.as_str())) };
                result.push_str(&match field {
                    Some(node) => self.field(node, properties, content)?,
                    None => format!("<a:r{}>{properties}{content}</a:r>", self.declaration),
                });
            }
        }
        let last = want.runs.last().map_or(&want.look.run, |run| &run.style);
        for run in blank { if let Some(node) = field(run) { result.push_str(&self.field(node, properties(run, last, false)?, format!("<a:t{}></a:t>", self.declaration))?); } }
        if !open.is_empty() { return Err(Error::Unsupported("the text has a date or a number that AISlide does not know. Its text and style are preserved; change it in PowerPoint".into())); }
        Ok(result)
    }

    /// The break behind a piece of a paragraph. It gives an empty line its height, and has the style of that line. Behind words it follows them
    /// where it states their old style.
    fn line_break(&self, piece: &Piece<'_, '_>, above: &Above, was: &Paragraph, want: &Paragraph) -> Result<String> {
        let Some(node) = piece.line_break else { return Ok(String::new()) };
        let properties = child(node, A, "rPr");
        let written = |properties: &str| format!("<a:br{}>{properties}</a:br>", self.declaration);
        if !node.has_tag_name((A, "br")) { return Ok(written(properties.map(|node| &self.xml[node.range()]).unwrap_or_default())); }
        let own = properties.map(text_styles::characters).unwrap_or_default();
        let style = |paragraph: &Paragraph| paragraph.runs.last().map_or_else(|| paragraph.look.run.clone(), |run| run.style.clone());
        let (was, want) = (style(was), style(want));
        let changes = if piece.runs.iter().all(|(_, text)| text.is_empty()) { self.character_changes(true, &own, above, &was, &want)? } else {
            let style = own.clone().or(&above.before).complete();
            let next = followed(&own.style, style.clone(), &was, &want);
            self.character_changes(true, &own, above, &style, &next)?
        };
        if changes.is_empty() { return Ok(self.xml[node.range()].to_owned()); }
        Ok(written(&self.element(properties, "rPr", &CHARACTERS, changes)?))
    }

    /// What `write` makes of a paragraph with the marks of PowerPoint's proofing, or without them where it is not what the file has: an edited
    /// paragraph has to be proofed again.
    fn proofed(&self, piece: &Piece<'_, '_>, write: impl Fn(bool) -> Result<String>) -> Result<String> {
        let marked = write(true)?;
        if piece.paragraph.is_none_or(|node| self.xml[node.range()] == marked) { Ok(marked) } else { write(false) }
    }

    fn paragraph(&self, piece: &Piece<'_, '_>, was: &Paragraph, want: &Paragraph, line: bool, marks: bool) -> Result<String> {
        let (properties, above) = self.paragraph_properties(piece, false, was, want)?;
        let runs = self.runs(piece, &above, was, want, line, marks)?;
        let end = piece.paragraph.and_then(|node| child(node, A, "endParaRPr"));
        let end = if runs.is_empty() {
            // An empty paragraph has the height of its end.
            let node = piece.runs.first().and_then(|(node, _)| child(*node, A, "rPr")).or(end);
            let style = |paragraph: &Paragraph| paragraph.runs.first().map(|run| run.style.clone()).unwrap_or_else(|| paragraph.look.run.clone());
            self.run_properties(node, "endParaRPr", piece.paragraph.is_none(), want.level == was.level, &above, &style(was), &style(want), false, marks)?
        } else { self.end(piece, &above, was, want, marks)? };
        self.whole(piece.paragraph, format!("{properties}{runs}{end}"))
    }

    /// A paragraph of several lines. Each comes with the piece of the file that it is made from, as it was and as it is now, and with `words`
    /// of its source.
    fn lines(&self, lines: &[(&Piece<'_, '_>, &Paragraph, &Paragraph, bool)], marks: bool) -> Result<String> {
        let (piece, was, want, _) = lines[0];
        let style = |line: &Paragraph| line.runs.last().map_or_else(|| line.look.run.clone(), |run| run.style.clone());
        let (mut content, above) = self.paragraph_properties(piece, false, was, want)?;
        for (index, (part, was, want, words)) in lines.iter().enumerate() {
            // A line of another paragraph took other values for its characters than it does here.
            let was = Paragraph { level: if part.of == piece.of { was.level } else { u8::MAX }, ..(*was).clone() };
            content.push_str(&self.runs(part, &above, &was, want, *words, marks)?);
            if index + 1 == lines.len() { continue; }
            if part.line_break.is_some() { content.push_str(&self.line_break(part, &above, &was, want)?); continue; }
            let properties = part.runs.last().and_then(|(node, _)| child(*node, A, "rPr"));
            let properties = self.run_properties(properties, "rPr", piece.paragraph.is_none(), want.level == was.level, &above, &style(&was), &style(want), false, marks)?;
            content.push_str(&format!("<a:br{}>{properties}</a:br>", self.declaration));
        }
        content.push_str(&self.end(piece, &above, was, want, marks)?);
        self.whole(piece.paragraph, content)
    }

    /// The end of a paragraph as the file has it. Where it states the style of the text element, as every text does that AISlide wrote, it takes
    /// the new one.
    fn end(&self, piece: &Piece<'_, '_>, above: &Above, was: &Paragraph, want: &Paragraph, marks: bool) -> Result<String> {
        let Some(node) = piece.paragraph.and_then(|node| child(node, A, "endParaRPr")) else { return Ok(String::new()) };
        let own = text_styles::characters(node);
        let style = own.clone().or(&above.before).complete();
        let next = followed(&own.style, style.clone(), &was.look.run, &want.look.run);
        let mut changes = self.character_changes(true, &own, above, &style, &next)?;
        if !marks { changes.attributes.extend(proofing(Some(node))); }
        if changes.is_empty() { Ok(self.xml[node.range()].to_owned()) } else { self.element(Some(node), "endParaRPr", &CHARACTERS, changes) }
    }

    fn whole(&self, node: Option<Node<'_, '_>>, content: String) -> Result<String> {
        let tag = match node {
            Some(node) => { let raw = &self.xml[node.range().start..start_end(self.xml, node)?]; raw.strip_suffix('/').unwrap_or(raw).trim_end().to_owned() }
            None => format!("<a:p{}", self.declaration),
        };
        let name = tag[1..].split([' ', '\t', '\r', '\n']).next().unwrap_or_default().to_owned();
        Ok(format!("{tag}>{content}</{name}>"))
    }
}

/// The line at `index` with the look of its whole paragraph: the space after that stands after its last line.
fn whole(lines: &[Paragraph], index: usize) -> Paragraph {
    let last = index + lines[index + 1..].iter().take_while(|line| line.continued).count();
    let mut whole = lines[index].clone();
    whole.look.after = lines[last].look.after;
    whole
}

/// The marks of PowerPoint for a text that it has proofed and for a word that it does not know, to be taken away.
fn proofing(node: Option<Node<'_, '_>>) -> Vec<(&'static str, Option<String>)> {
    ["dirty", "err"].into_iter().filter(|name| node.is_some_and(|node| node.attribute(*name).is_some())).map(|name| (name, None)).collect()
}

/// Whether two paragraphs have the same bullet, indents and spacing.
fn same_look(was: &Look, want: &Look) -> bool {
    let bare = |look: &Look| Look { run: RunStyle::default(), ..look.clone() };
    bare(was) == bare(want)
}

/// Whether two paragraphs are written alike. How characters look that state nothing shows only where a paragraph has no runs.
fn alike(was: &Paragraph, want: &Paragraph) -> bool {
    was.continued == want.continued && was.level == want.level && was.runs == want.runs && same_look(&was.look, &want.look) && (!was.runs.is_empty() || was.look.run == want.look.run)
}

/// Whether a paragraph states the old style of its text element at its end or for its characters, where the edit changes that style.
fn follows(piece: &Piece<'_, '_>, was: &RunStyle, want: &RunStyle) -> bool {
    was != want && piece.paragraph.into_iter().flat_map(|node| [child(node, A, "endParaRPr"), child(node, A, "pPr").and_then(|node| child(node, A, "defRPr"))]).flatten().any(|node| {
        let own = text_styles::characters(node).style;
        followed(&own, own.clone(), was, want) != own
    })
}

/// The scale with which PowerPoint shrinks the text. A text without one says nothing about it, and takes what its parents say.
fn autofit_change(writer: &Writer<'_>, was: Option<Autofit>, want: Option<Autofit>) -> Option<(&'static [&'static str], Option<String>)> {
    let attributes: String = want.iter().flat_map(|fit| fit.attributes()).map(|(name, value)| format!(" {name}=\"{value}\"")).collect();
    (was != want).then(|| (FITS, want.map(|_| format!("<a:normAutofit{}{attributes}/>", writer.declaration))))
}

/// What the paragraphs of the file cannot be written with: an equation, or another object among the runs.
pub(crate) fn check_content(node: Node<'_, '_>) -> Result<()> {
    fn unknown<'a, 'input>(node: Node<'a, 'input>, names: &[&str]) -> Option<Node<'a, 'input>> {
        node.children().find(|node| node.is_element() && (node.tag_name().namespace() != Some(A) || !names.contains(&node.tag_name().name())))
    }
    let other = unknown(node, &["pPr", "r", "br", "fld", "endParaRPr"]).or_else(|| node.children().filter(|node| node.has_tag_name((A, "r"))).find_map(|node| unknown(node, &["rPr", "t"])));
    match other { Some(node) => Err(Error::Unsupported(format!("a paragraph has {}, which the model does not have; its text and style are preserved", node.tag_name().name()))), None => Ok(()) }
}

/// The list style of a text whose frame has a new style. The first level of a placeholder on a layout or a master is the frame of the texts on
/// the slides. A text of a slide states its style in its runs: its list style changes only where it states the old one. A layout whose master
/// was edited, or that has another master, states what that one no longer gives it.
fn list_changes(writer: &mut Writer<'_>, body: Node<'_, '_>, inherited: &Inherited, template: bool, was: &Frame, want: &Frame) -> Result<Option<String>> {
    let list = child(body, A, "lstStyle");
    let settles = template && !writer.same_parents;
    let mut changes = Changes::default();
    for (index, name) in LIST[1..10].iter().enumerate() {
        let settles = settles && index == 0;
        let node = list.and_then(|list| child(list, A, name));
        let own = node.map(text_styles::level).unwrap_or_default();
        let look = writer.parents.looks[index].clone();
        let mut next = look.clone();
        // A level that has the value of the frame follows it.
        let follows = |same: bool, stated: bool| if template { index == 0 || same } else { same && stated };
        macro_rules! follow { ($($field:ident),*) => { $(if (was.run.$field != want.run.$field || settles && want.run.$field.is_some() && look.run.$field != want.run.$field) && follows(look.run.$field == was.run.$field, own.run.style.$field.is_some()) { next.run.$field = want.run.$field.clone(); })* }; }
        follow!(bold, italic, underline, font_size, color, font_family);
        if (was.alignment != want.alignment || settles && look.alignment != want.alignment) && follows(look.alignment == was.alignment, own.alignment.is_some()) { next.alignment = want.alignment; }
        if (was.bullet != want.bullet || settles && look.marker.kind() != want.bullet) && follows(look.marker.kind() == was.bullet, own.states_marker()) {
            let open = text_styles::open_look(want, index as u8);
            next.marker = open.marker; next.margin = open.margin; next.indent = open.indent;
        }
        if next == look { continue; }
        let parent = &inherited.above().levels[index];
        let mut level = writer.paragraph_changes(true, &own, parent, parent, &look, &next)?;
        let characters = writer.character_changes(true, &own.run, &Above::of(&parent.run, &parent.run), &look.run, &next.run)?;
        if !characters.is_empty() { level.children.push((&["defRPr"], Some(writer.element(node.and_then(|node| child(node, A, "defRPr")), "defRPr", &CHARACTERS, characters)?))); }
        if !level.is_empty() { changes.children.push((std::slice::from_ref(name), Some(writer.element(node, name, &PARAGRAPH, level)?))); }
        writer.parents.levels[index] = writer.parents.levels[index].clone().changed(&look, &next); writer.parents.looks[index] = next;
    }
    if changes.is_empty() { return Ok(None); }
    writer.element(list, "lstStyle", &LIST, changes).map(Some)
}

/// Brings every level of the titles and the bodies of a master or a layout to another size (`canvas::text_factor`): the list styles of its placeholders and the text
/// styles of a master. The model has no more of them than its texts show. The answer is false for a master with the text styles of AISlide, whose texts
/// state their look themselves: there only what somebody types into a body in PowerPoint takes it from the master. `ours` leaves all others as they are.
pub(crate) fn scale_levels(package: &mut Package, path: &str, factor: f64, ours: bool) -> Result<bool> {
    let xml = package.text(path)?.to_owned();
    let document = parse(&xml)?;
    let root = document.root_element();
    let styles = child(root, P, "txStyles");
    let own = styles.is_some_and(text_styles::written_by_aislide);
    let mut edits = Edits::new();
    if own {
        let body = styles.and_then(|styles| child(styles, P, "bodyStyle")).filter(|body| [("a", A), ("p", P)].iter().all(|(prefix, namespace)| body.lookup_namespace_uri(Some(*prefix)) == Some(*namespace)));
        if let Some((body, size)) = body.and_then(|body| Some((body, text_styles::own_body_size(body)?))) {
            let next = crate::pptx::body_style((f64::from(size) * factor).round().clamp(100.0, 400_000.0) as u32);
            if let Some(style) = child(parse(&next)?.root_element(), P, "bodyStyle") { edits.push((body.range(), next[style.range()].to_owned())); }
        }
    } else if !ours {
        let lists = styles.into_iter().flat_map(|styles| styles.children()).filter(|node| node.has_tag_name((P, "titleStyle")) || node.has_tag_name((P, "bodyStyle")))
            .chain(root.descendants().filter(|node| crate::native::is_placeholder(*node)).filter_map(|shape| child(child(shape, P, "txBody")?, A, "lstStyle")));
        for level in lists.flat_map(|list| list.children()).filter(|node| LIST[..10].contains(&node.tag_name().name())) {
            for node in level.descendants() {
                let (names, least, most): (&[&str], f64, f64) = match node.tag_name().name() {
                    "defRPr" => (&["sz"], 100.0, 400_000.0),
                    "buSzPts" => (&["val"], 100.0, 400_000.0),
                    "spcPts" => (&["val"], 0.0, 158_400.0),
                    "tab" => (&["pos"], -51_206_400.0, 51_206_400.0),
                    _ if node == level => (&["marL", "marR", "indent", "defTabSz"], -51_206_400.0, 51_206_400.0),
                    _ => continue,
                };
                for attribute in node.attributes().filter(|attribute| attribute.namespace().is_none() && names.contains(&attribute.name())) {
                    let Ok(value) = attribute.value().trim().parse::<f64>() else { continue };
                    edits.push((attribute.range_value(), ((value * factor).round().clamp(least, most) as i64).to_string()));
                }
            }
        }
    }
    if !edits.is_empty() { package.replace_part(path, crate::native_save::apply(xml, edits)?)?; }
    Ok(!own && !ours)
}

const SIDES: [&str; 4] = ["lIns", "rIns", "tIns", "bIns"];

fn anchor(value: VerticalAlign) -> &'static str { match value { VerticalAlign::Top => "t", VerticalAlign::Middle => "ctr", VerticalAlign::Bottom => "b" } }

/// The insets that the file gives a text: its own ones, those of its parents, or those of the format.
fn stated_insets(node: Option<Node<'_, '_>>, inherited: &Inherited) -> [i64; 4] {
    let (parents, open) = (inherited.insets(), inherited.open_insets());
    [0, 1, 2, 3].map(|index| node.and_then(|node| node.attribute(SIDES[index])).and_then(|value| value.parse().ok()).or(parents[index]).unwrap_or(open[index]))
}

/// Whether these insets in the file are those that the deck has for the text. `overhang` is that of `native::before_cut`.
fn shows_insets(element: &Element, stated: [i64; 4], overhang: [f64; 4]) -> bool {
    let Some((_, _, format)) = Frame::of(element) else { return true };
    let (shown, want) = (crate::native::shown_insets(element, stated, overhang), format.padding.clone().unwrap_or_default());
    [(shown.left, want.left), (shown.right, want.right), (shown.top, want.top), (shown.bottom, want.bottom)].iter().all(|(shown, want)| (shown - want).abs() < 1e-6)
}

/// How the file has a text after a save that the deck has set back at the edge of the page (`native::before_cut`): at the place of its parents, at
/// its own one, or where the edit has put it.
fn edge(shape: Node<'_, '_>, parent: &Inherited, old: &Element, new: &Element, around: &Surroundings<'_>) -> (Option<Element>, [f64; 4]) {
    let own = child(shape, P, "spPr").is_some_and(|node| child(node, A, "xfrm").is_some());
    let stays = old.bounds() == new.bounds();
    let follows = matches!(new, Element::Text { format, .. } if format.inherit_layout) || inherits_position(shape, old, new, around, around.scale);
    if follows || !own && stays && !displaced(shape, old, new, around, around.scale) { crate::native::before_cut(None, parent.spot(), new, around.scale) }
    else { crate::native::before_cut(Some(shape).filter(|_| own && stays), None, new, around.scale) }
}

/// The insets and the anchor of the body that the parents do not give it. `was` is the text before the edit, where it had the same parents.
/// `overhang` tells how far its frame in the file goes over the page (`native::before_cut`). An earlier version did not set such a text back.
fn body_changes(node: Option<Node<'_, '_>>, inherited: &Inherited, was: Option<&Element>, want: &Element, overhang: Option<[f64; 4]>) -> Changes {
    let mut changes = Changes::default();
    let Some((_, _, format)) = Frame::of(want) else { return changes };
    let before = was.and_then(Frame::of).map(|(_, _, format)| format);
    let values = |element: &Element| crate::model::drawing_text_insets(element).map(|padding| [padding.left, padding.right, padding.top, padding.bottom].map(|value| (value * 9525.0).round() as i64));
    let next = values(want);
    let own = SIDES.map(|name| node.and_then(|node| node.attribute(name)).and_then(|value| value.parse::<i64>().ok()));
    let parents = inherited.insets();
    let stated = stated_insets(node, inherited);
    if was.is_none_or(|was| values(was) != next) && !overhang.is_some_and(|overhang| shows_insets(want, stated, overhang)) {
        let [left, top, right, bottom] = overhang.unwrap_or_default();
        for (index, lost) in [left, right, top, bottom].into_iter().enumerate() {
            let value = next.map_or(0, |next| next[index]) + (lost * 9525.0).round() as i64;
            if stated[index] != value { changes.attributes.push((SIDES[index], (own[index].is_none() || parents[index] != Some(value)).then(|| value.to_string()))); }
        }
    }
    if before.is_none_or(|before| before.vertical != format.vertical) {
        let (own, parent) = (node.and_then(|node| node.attribute("anchor")), inherited.anchor());
        let shown = own.map(|value| match value { "ctr" => VerticalAlign::Middle, "b" => VerticalAlign::Bottom, _ => VerticalAlign::Top }).or(parent).unwrap_or_default();
        if shown != format.vertical { changes.attributes.push(("anchor", (own.is_none() || parent != Some(format.vertical)).then(|| anchor(format.vertical).to_owned()))); }
    }
    changes
}

/// Whether this writer has the text of `shape`. A text box that is as AISlide writes it (`generated`) stays with `native_save`, and so does a
/// text on a master with the text styles of AISlide that is whole in itself or as AISlide writes one that inherits its style. AISlide writes no
/// text that shrinks by itself, and none with `marked` characters.
fn takes(inherited: &Inherited, body: Node<'_, '_>, generated: Option<Node<'_, '_>>) -> bool {
    let own = || generated.is_some_and(|generated| xml_value_with_hyperlinks(body, true) == xml_value_with_hyperlinks(generated, true));
    Autofit::read(body).is_some() || marked(body, inherited.placeholder) || !(inherited.plain() && text_styles::complete(body, inherited.placeholder.then(|| inherited.above())) || (inherited.plain() || !inherited.placeholder) && own())
}

/// Whether the characters of a text say more than the model knows: `kumimoji`, which PowerPoint puts on all that is typed with a Japanese
/// keyboard, and in a placeholder, which gets another look with its layout, anything else, such as the space between letters. `native_save`
/// refuses such a text, and this writer leaves these things where they are.
fn marked(body: Node<'_, '_>, placeholder: bool) -> bool {
    body.descendants().filter(|node| node.has_tag_name((A, "rPr")) || node.has_tag_name((A, "endParaRPr"))).flat_map(|node| node.attributes())
        .any(|attribute| attribute.name() == "kumimoji" || placeholder && !["lang", "altLang", "sz", "b", "i", "u", "baseline", "dirty", "err"].contains(&attribute.name()))
}

/// `edited` is the placeholder of a text that has another one than in the file.
fn inherited(shape: Node<'_, '_>, around: &Surroundings<'_>, edited: Option<Option<&crate::model::Placeholder>>) -> Inherited {
    around.styles.inherited(around.package, around.path, shape.document().root_element().tag_name().name(), shape, edited)
}

/// Whether an edited text of a slide comes to this writer, and an error where it cannot write it.
pub(crate) fn accepts(package: &Package, path: &str, shape: Node<'_, '_>, body: Node<'_, '_>, styles: &TextStyles) -> Result<bool> {
    let _colors = crate::native::enter_part_color_map(package, path);
    let around = Surroundings { styles, package, path, scale: (9525.0, 9525.0), page: (1280, 720), styled: true, moved: false, templates: &[] };
    if body.descendants().any(|node| node.has_tag_name((A, "fld"))) || !takes(&inherited(shape, &around, None), body, None) { return Ok(false); }
    for paragraph in body.children().filter(|node| node.has_tag_name((A, "p"))) { check_content(paragraph)?; }
    Ok(true)
}

/// Whether this writer can change a text that `native_save` refuses (`Way::Refused` and `Way::Cell`).
pub(crate) fn can_patch(body: Node<'_, '_>) -> bool {
    !body.descendants().any(|node| node.has_tag_name((A, "fld"))) && body.children().filter(|node| node.has_tag_name((A, "p"))).all(|paragraph| check_content(paragraph).is_ok())
}

/// Whether the text of `shape` shows what the model has as it stands in the file, with the parents that it has now. `old` is the text before the
/// edit, and `edited` tells that it had another placeholder.
pub(crate) fn shows(shape: Node<'_, '_>, body: Node<'_, '_>, old: &Element, element: &Element, around: &Surroundings<'_>, edited: bool) -> bool {
    let Some((text, style)) = text_styles::style(element) else { return false };
    let format = &style.3;
    if crate::native::body_text(body) != text { return false; }
    let template = format.placeholder.as_ref().and_then(|placeholder| around.templates.iter().find(|template| matches!(template, Element::Text { format, .. } if format.placeholder.as_ref() == Some(placeholder))));
    let read = || { let _measures = crate::reading::of_first().then(crate::rich_text::Earlier::begin); crate::native::text_format(around.package, around.path, body, template) };
    let Ok(mut plain) = read() else { return false };
    if around.styled {
        let parent = inherited(shape, around, edited.then_some(format.placeholder.as_ref()));
        let (whole, overhang) = edge(shape, &parent, old, element, around);
        if !shows_insets(whole.as_ref().unwrap_or(element), stated_insets(child(body, A, "bodyPr"), &parent), overhang) { return false; }
        plain.3.padding = format.padding.clone();
    }
    let read = if around.styled { around.styles.read(around.package, around.path, shape, body, &plain, edited.then_some(format.placeholder.as_ref())).unwrap_or(plain) } else { plain };
    format.autofit == read.3.autofit && format.hyperlink == read.3.hyperlink && text_styles::same(text, &style, &read, true)
}

/// `shows` for an element that the edit left alone, together with its place: then only its parents changed, and there is nothing to write.
pub(crate) fn settled(shape: Node<'_, '_>, element: &Element, around: &Surroundings<'_>, scale: (f64, f64)) -> bool {
    Frame::of(element).is_none() || child(shape, P, "txBody").is_some_and(|body| shows(shape, body, element, element, around, false)) && !displaced(shape, element, element, around, scale)
}

/// Whether the parents of a text have it where the model has it, to an EMU. An earlier version knew no edge of the page and no turn there.
fn in_place(parent: &Inherited, element: &Element, around: &Surroundings<'_>, scale: (f64, f64)) -> bool {
    let (_, x, y, width, height) = element.bounds();
    parent.spot().is_some_and(|spot| if around.styled { crate::native::stands_at(element, spot, scale, around.page) } else { spot.frame.into_iter().zip([x * scale.0, y * scale.1, width * scale.0, height * scale.1]).all(|(value, bound)| (value as f64 - bound).abs() <= 1.0) })
}

/// Whether a text goes to the place that its new or edited layout gives it, so that the file needs none for it.
pub(crate) fn inherits_position(shape: Node<'_, '_>, old: &Element, new: &Element, around: &Surroundings<'_>, scale: (f64, f64)) -> bool {
    let (Some((_, _, before)), Some((_, _, after))) = (Frame::of(old), Frame::of(new)) else { return false };
    if !around.styled || !around.moved || after.placeholder.is_none() || after.inherit_layout || old.visual() != new.visual() { return false; }
    // A turned text says so where it has its place.
    let Some(own) = child(shape, P, "spPr").map(|node| child(node, A, "xfrm")) else { return false };
    if own.is_some_and(|node| node.attributes().len() > 0 || new.visual().is_some()) { return false; }
    in_place(&inherited(shape, around, (before.placeholder != after.placeholder).then_some(after.placeholder.as_ref())), new, around, scale)
}

/// Whether a text that did not move needs a place in the file: the file leaves it to the layout, and the text has lost that one.
pub(crate) fn displaced(shape: Node<'_, '_>, old: &Element, new: &Element, around: &Surroundings<'_>, scale: (f64, f64)) -> bool {
    let (Some((_, _, before)), Some((_, _, after))) = (Frame::of(old), Frame::of(new)) else { return false };
    let edited = before.placeholder != after.placeholder;
    if !around.styled || !around.moved && !edited || child(shape, P, "spPr").is_none_or(|node| child(node, A, "xfrm").is_some()) { return false; }
    !in_place(&inherited(shape, around, edited.then_some(after.placeholder.as_ref())), new, around, scale)
}

/// Whether a text that no longer follows its layout is still where the layout has it, so that the file needs no position for it.
/// `generated` is the old element as AISlide writes it.
pub(crate) fn keeps_position(shape: Node<'_, '_>, generated: Node<'_, '_>, old: &Element, new: &Element, around: &Surroundings<'_>, scale: (f64, f64)) -> bool {
    let (Some((_, _, before)), Some((_, _, after))) = (Frame::of(old), Frame::of(new)) else { return false };
    let own = child(shape, P, "spPr").is_some_and(|node| child(node, A, "xfrm").is_some());
    if own || !before.inherit_layout || after.inherit_layout || before.placeholder != after.placeholder || old.visual().is_some() || new.visual().is_some() { return false; }
    let Some(body) = child(shape, P, "txBody") else { return false };
    let parent = inherited(shape, around, None);
    takes(&parent, body, child(generated, P, "txBody")) && in_place(&parent, new, around, scale)
}

/// Writes what changed between `old` and `new` into the text of `shape`. The answer is false for a text that `native_save` writes.
/// `generated` is the old text as AISlide writes it, and `next` the new one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn patch(xml: &str, shape: Node<'_, '_>, body: Node<'_, '_>, generated: Node<'_, '_>, next: Node<'_, '_>, old: &Element, new: &Element, around: &Surroundings<'_>, hyperlinks: &BTreeMap<String, String>, way: Way, edits: &mut Edits) -> Result<bool> {
    let (Some((old_text, was_frame, old_format)), Some((text, frame, format))) = (Frame::of(old), Frame::of(new)) else { return Ok(false) };
    let (was_frame, frame) = (was_frame.written(), frame.written());
    let edited = old_format.placeholder != format.placeholder;
    let cell = way == Way::Cell;
    // `fields` writes the value of a date or a number that changes alone, and leaves everything around it as it is. Here such a text gets another style, or
    // the one that it would lose with other parents. Its words and its fields have to be the same.
    let content = |text: &str, format: &crate::model::TextFormat| crate::rich_text::paragraphs(text, format).into_iter().map(|paragraph| (paragraph.continued, paragraph.runs.into_iter().map(|run| (run.field.is_none().then_some(run.text), run.field)).collect::<Vec<_>>())).collect::<Vec<_>>();
    let fields = crate::fields::has_fields(old) || crate::fields::has_fields(new) || body.descendants().any(|node| node.has_tag_name((A, "fld")));
    let values = fields && !around.moved && !edited && crate::fields::values_alone(old, new)?;
    if fields && (cell || !around.styled || values || content(old_text, old_format) != content(text, format)) { return Ok(false); }
    let parent = inherited(shape, around, edited.then_some(format.placeholder.as_ref()));
    let broken = |format: &crate::model::TextFormat| format.paragraphs.iter().any(|paragraph| paragraph.continued);
    if !fields && way == Way::Taken && !broken(old_format) && !broken(format) && !takes(&parent, body, child(generated, P, "txBody")) { return Ok(false); }
    let link = if old_format.hyperlink == format.hyperlink { None } else {
        if !crate::native_save::uniform_hyperlinks(body, hyperlinks) { return Err(Error::Unsupported("the text has different hyperlinks, which the model does not have; they are preserved".into())); }
        Some(next.descendants().find(|node| node.has_tag_name((A, "hlinkClick"))).and_then(|node| node.attribute((R, "id"))).map(str::to_owned))
    };
    let declaration = if body.lookup_namespace_uri(Some("a")) == Some(A) { String::new() } else { format!(" xmlns:a=\"{A}\"") };
    let whole_link = body.descendants().find(|node| node.has_tag_name((A, "hlinkClick"))).filter(|_| link.is_none() && format.hyperlink.is_some() && crate::native_save::uniform_hyperlinks(body, hyperlinks)).map(|node| xml[node.range()].to_owned());
    let states = cell || parent.plain() && (fields || way == Way::Refused || broken(old_format) || broken(format));
    let mut writer = Writer { xml, broken: broken(old_format), styled: around.styled, cell, states, same_parents: cell || !around.moved && !edited, before: parent.parents().into_owned(), parents: parent.parents().into_owned(), declaration, link, whole_link };
    let template = format.placeholder.is_some() && !shape.document().root_element().has_tag_name((P, "sld"));
    // The list style of a placeholder on a layout gives its frame. Under another master the file shows another one than the text had.
    let stands = if template && around.styled && !writer.same_parents { Frame::from(&writer.parents.looks[0]) } else { was_frame.clone() };
    let list = if stands != frame || template && !writer.same_parents { list_changes(&mut writer, body, &parent, template, &stands, &frame)? } else { None };
    if let Some(list) = list {
        match (child(body, A, "lstStyle"), child(body, A, "bodyPr")) {
            (Some(node), _) => edits.push((node.range(), list)),
            (None, Some(node)) => edits.push((node.range().end..node.range().end, list)),
            _ => return Err(Error::Unsupported("native body properties missing".into())),
        }
    }
    let was_body = writer.settled().then_some(old);
    let edge = (around.styled && !cell).then(|| edge(shape, &parent, old, new, around));
    let placed = edge.as_ref().and_then(|(whole, _)| whole.as_ref()).filter(|_| was_body.is_none()).unwrap_or(new);
    let mut changes = body_changes(child(body, A, "bodyPr"), &parent, was_body, placed, edge.as_ref().map(|(_, overhang)| *overhang));
    // An earlier version read the text without its scale. That goes with the first edit that needs another one.
    let (was_fit, fit) = if around.styled { (old_format.autofit, format.autofit) } else { let fit = Autofit::read(body); (fit, fit.map(|fit| if crate::autofit::resized(old, new) { Autofit::FULL } else { fit })) };
    changes.children.extend(autofit_change(&writer, was_fit, fit));
    if !changes.is_empty() {
        let node = child(body, A, "bodyPr").ok_or_else(|| Error::Unsupported("native body properties missing".into()))?;
        writer.change(node, &BODY, changes, edits)?;
    }
    let pieces = pieces(body);
    let was = text_styles::expand(old_text, &was_frame, old_format);
    let want = text_styles::expand(text, &frame, format);
    if pieces.len() != was.len() { return Err(Error::Unsupported("the paragraphs of the text are not those of the model; its text and style are preserved".into())); }
    // What a paragraph of the file shows with its new parents. One that did not change may show something else there.
    let now = (!writer.settled()).then(|| text_styles::resolved(body, &writer.parents));
    let steady = |old: usize, new: usize| now.as_ref().is_none_or(|now| now.len() == was.len() && text_styles::show_same(&now[old], &want[new]));
    let same = |old: usize, new: usize| writer.link.is_none() && steady(old, new) && alike(&was[old], &want[new]) && !follows(&pieces[old], &was[old].look.run, &want[new].look.run);
    if was.len() == want.len() && (0..was.len()).all(|index| same(index, index)) { return Ok(true); }
    let lines = |paragraphs: &[Paragraph]| -> Vec<String> { paragraphs.iter().map(|paragraph| paragraph.runs.iter().map(|run| run.text.as_str()).collect()).collect() };
    let sources = text_origins::paragraphs(&lines(&was), &lines(&want), |old, new| alike(&was[old], &want[new]));
    let nodes: Vec<_> = body.children().filter(|node| node.has_tag_name((A, "p"))).collect();
    let mut written: Vec<String> = vec![String::new(); nodes.len()];
    let mut added = String::new();
    let mut placed: Vec<Option<usize>> = vec![None; was.len()];
    for (new, source) in sources.iter().enumerate() { if source.place { placed[source.old] = Some(new); } }
    // A paragraph with line breaks stays one while only the text and the style of its runs change.
    let joined = |of: usize| {
        let parts: Vec<_> = (0..pieces.len()).filter(|index| pieces[*index].of == of).collect();
        parts.iter().all(|old| placed[*old].is_some_and(|new| new == placed[parts[0]].unwrap_or(usize::MAX) + (old - parts[0]) && was[*old].continued == want[new].continued && was[*old].level == want[new].level && same_look(&was[*old].look, &want[new].look)))
            && placed[parts[0]].and_then(|new| want.get(new + parts.len())).is_none_or(|next| !next.continued)
    };
    let untouched: Vec<bool> = (0..nodes.len()).map(|of| (0..pieces.len()).filter(|index| pieces[*index].of == of).all(|old| placed[old].is_some_and(|new| same(old, new))) && joined(of)).collect();
    // The paragraph of the file that the next new line stands behind.
    let mut behind = None;
    for (new, source) in sources.iter().enumerate() {
        let (old, piece) = (source.old, &pieces[source.old]);
        if source.place { behind = Some(piece.of); }
        if source.place && untouched[piece.of] { continue; }
        if let Some(node) = piece.paragraph { check_content(node)?; }
        if source.place && !piece.whole && joined(piece.of) {
            // The first piece writes the paragraph with all of them.
            if old > 0 && pieces[old - 1].of == piece.of { continue; }
            let node = piece.paragraph.ok_or_else(|| Error::Invalid("native paragraph missing".into()))?;
            let count = pieces[old..].iter().take_while(|part| part.of == piece.of).count();
            // The space after the paragraph stands after its last part.
            let ends = |paragraphs: &[Paragraph]| { let mut whole = paragraphs[0].clone(); whole.look.after = paragraphs[count - 1].look.after; whole };
            let (before, after) = (ends(&was[old..]), ends(&want[new..]));
            written[piece.of] = writer.proofed(piece, |marks| {
                let (mut content, above) = writer.paragraph_properties(piece, true, &before, &after)?;
                for (part, piece) in pieces[old..old + count].iter().enumerate() {
                    content.push_str(&writer.runs(piece, &above, &was[old + part], &want[new + part], sources[new + part].words, marks)?);
                    content.push_str(&writer.line_break(piece, &above, &was[old + part], &want[new + part])?);
                }
                content.push_str(&writer.end(piece, &above, &was[old], &want[new], marks)?);
                writer.whole(Some(node), content)
            })?;
            continue;
        }
        // A line behind a line break is written with its paragraph.
        if want[new].continued { continue; }
        let (before, after) = (whole(&was, old), whole(&want, new));
        let rest = (new + 1..want.len()).take_while(|index| want[*index].continued).map(|index| { let old = sources[index].old; (&pieces[old], &was[old], &want[index], sources[index].words) });
        let lines: Vec<_> = std::iter::once((piece, &before, &after, source.words)).chain(rest).collect();
        for (piece, ..) in &lines { if let Some(node) = piece.paragraph { check_content(node)?; } }
        let paragraph = writer.proofed(piece, |marks| if lines.len() == 1 { writer.paragraph(piece, &before, &after, source.words, marks) } else { writer.lines(&lines, marks) })?;
        // A text that starts with new paragraphs has them before the first one of the file.
        match behind { Some(of) => written[of].push_str(&paragraph), None => added.push_str(&paragraph) }
    }
    for (of, node) in nodes.iter().enumerate() {
        let range = if untouched[of] { node.range().end..node.range().end } else { check_content(*node)?; node.range() };
        let mut value = std::mem::take(&mut written[of]);
        let range = if of == 0 && !added.is_empty() {
            value.insert_str(0, &added);
            if untouched[of] { node.range().start..node.range().start } else { range }
        } else { range };
        if !range.is_empty() || !value.is_empty() { edits.push((range, value)); }
    }
    Ok(true)
}

/// The XML of a text that is new in a part. `generated` is the element as AISlide writes it. On a slide the text has no more than its layout
/// does not give it. The text of a layout or a master stays whole: the slides take their style from it.
pub(crate) fn compose(generated: String, element: &Element, around: &Surroundings<'_>) -> Result<String> {
    let Some((text, frame, format)) = Frame::of(element) else { return Ok(generated) };
    if format.placeholder.is_none() || !around.styled && crate::fields::has_fields(element) { return Ok(generated); }
    // A new slide is not in the package yet.
    if crate::native::doc(around.package, around.path).is_some_and(|document| !document.root_element().has_tag_name((P, "sld"))) { return Ok(generated); }
    let document = parse(&generated)?;
    let shape = document.root_element();
    let Some(body) = child(shape, P, "txBody") else { return Ok(generated) };
    let parent = around.styles.inherited(around.package, around.path, "sld", shape, None);
    if parent.plain() { return Ok(generated); }
    let link = format.hyperlink.as_ref().map(|_| shape.descendants().find(|node| node.has_tag_name((A, "hlinkClick"))).and_then(|node| node.attribute((R, "id"))).map(str::to_owned));
    let writer = Writer { xml: &generated, broken: true, styled: around.styled, cell: false, states: false, same_parents: true, before: parent.above().clone(), parents: parent.above().clone(), declaration: String::new(), link, whole_link: None };
    // What an earlier version read from the layout is no edit of the text.
    let template = around.templates.iter().filter(|_| !around.styled).filter_map(Frame::of).find(|(_, _, template)| template.placeholder == format.placeholder).map(|(_, frame, _)| frame.written());
    let mut content = String::new();
    let empty = Piece { paragraph: None, runs: Vec::new(), line_break: None, of: 0, whole: true };
    let want = text_styles::expand(text, &frame, format);
    let was: Vec<_> = want.iter().map(|want| {
        let look = template.as_ref().map(|frame| text_styles::open_look(frame, want.level)).unwrap_or_else(|| writer.parents.looks[usize::from(want.level)].clone());
        Paragraph { level: want.level, look, runs: Vec::new(), continued: want.continued }
    }).collect();
    for index in (0..want.len()).filter(|index| !want[*index].continued) {
        let head = whole(&want, index);
        let lines: Vec<_> = std::iter::once((&empty, &was[index], &head, true)).chain((index + 1..want.len()).take_while(|index| want[*index].continued).map(|index| (&empty, &was[index], &want[index], true))).collect();
        content.push_str(&if lines.len() == 1 { writer.paragraph(&empty, &was[index], &head, true, true)? } else { writer.lines(&lines, true)? });
    }
    let overhang = around.styled.then(|| crate::native::before_cut(None, parent.spot().filter(|_| format.inherit_layout), element, around.scale).1);
    let mut changes = body_changes(None, &parent, None, element, overhang);
    changes.children.extend(autofit_change(&writer, None, format.autofit));
    let properties = writer.element(None, "bodyPr", &BODY, changes)?;
    let range = start_end(&generated, body)? + 1..body.range().start + generated[body.range()].rfind("</").unwrap_or(0);
    let mut result = generated.clone();
    result.replace_range(range, &format!("{properties}<a:lstStyle/>{content}"));
    Ok(result)
}
