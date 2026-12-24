//! Tab characters in laid-out text, for measuring and for drawing alike.
//!
//! PowerPoint moves to the next tab stop, a fixed place in the text area: one that the paragraph sets, else the next whole inch. The
//! layout library makes a tab as wide as several space characters instead and counts from the start of the paragraph, also on a wrapped
//! line. Here a tab is laid out as one space with a letter spacing that ends at the stop, so that wrapping and alignment stay the
//! library's.
use crate::{model::TextFormat, paragraph_lines::INDENT, rich_text::{RichParagraph, TabAlign}};
use cosmic_text::{Align, Attrs, AttrsOwned, Buffer, FontSystem};

/// The distance between PowerPoint's default tab stops: one inch.
const DEFAULT_STOP: f64 = 96.0;
/// How often one paragraph is laid out to place its tabs. A pass settles at least one more line; what is left after the last is reported.
const MAX_PASSES: usize = 40;
/// Text that ends this close to a stop has reached it, and the next tab goes on to the stop behind. Widths are single precision.
const SAME_PLACE: f64 = 0.05;

pub(crate) const TAB_APPROXIMATION: &str = "TAB_APPROXIMATION";

/// What a preview says about tabs that it draws, but not surely where PowerPoint does.
pub(crate) fn approximation(place: &str) -> String {
    format!("Tab stops are approximate in {place}: PowerPoint may place the text after a tab elsewhere (the exported PPTX keeps the tab). Left-align the text, or use spaces, a table column or separate text elements where the position matters")
}

/// The pieces of a run between its tabs. Each tab becomes a space on its own, marked by having a letter spacing at all; it is one byte
/// long like the tab, so places in the text stay the same. A run without tabs is one piece.
pub(crate) fn pieces<'a>(text: &'a str, attrs: Attrs<'a>) -> Vec<(&'a str, Attrs<'a>)> {
    if !text.contains('\t') { return vec![(text, attrs)]; }
    let mut pieces = Vec::new();
    for (index, piece) in text.split('\t').enumerate() {
        if index > 0 { pieces.push((" ", attrs.clone().letter_spacing(0.0))); }
        if !piece.is_empty() { pieces.push((piece, attrs.clone())); }
    }
    pieces
}

/// The tab stops of a paragraph in pixels from the edge of the text area, and the place of its lines there.
struct Stops { own: Vec<(f64, TabAlign)>, margin: f64 }

impl Stops {
    fn new(paragraph: &RichParagraph, format: &TextFormat, size: f64) -> Self {
        let mut own: Vec<_> = paragraph.tabs.iter().map(|tab| (f64::from(tab.position) / 9525.0, tab.alignment)).collect();
        // The left margin is a stop as well when the first line hangs out of it, as in a list whose numbers were typed by hand.
        let (margin, indent) = crate::rich_text::paragraph_indents(paragraph, format, size);
        let margin = f64::from(margin) / 9525.0;
        if indent < 0 { own.push((margin, TabAlign::Left)); }
        own.sort_by(|one, other| one.0.total_cmp(&other.0));
        Self { own, margin }
    }

    /// The stop behind a place in the line. Default stops count only behind the paragraph's own ones.
    fn behind(&self, place: f64) -> (f64, TabAlign) {
        let place = self.margin + place + SAME_PLACE;
        let (stop, alignment) = self.own.iter().copied().find(|(stop, _)| *stop > place)
            .unwrap_or((((place / DEFAULT_STOP).floor() + 1.0) * DEFAULT_STOP, TabAlign::Left));
        (stop - self.margin, alignment)
    }
}

/// Moves the text behind each tab of `buffer`, which holds the `pieces` of one paragraph, to its stop and lays the paragraph out again.
/// Answers where the result is only an approximation of PowerPoint's.
pub(crate) fn place(fonts: &mut FontSystem, buffer: &mut Buffer, paragraph: &RichParagraph, format: &TextFormat, size: f64) -> Option<&'static str> {
    let stops = Stops::new(paragraph, format, size);
    let available = buffer.size().0.map_or(f64::INFINITY, f64::from);
    // Stops are places in a left-aligned line; the line is moved as a whole afterwards.
    let alignments: Vec<_> = buffer.lines.iter().map(|line| line.align()).collect();
    let mut approximate = alignments.iter().any(|align| !matches!(align, None | Some(Align::Left))).then_some("text that is not left-aligned");
    for line in &mut buffer.lines { line.set_align(Some(Align::Left)); }
    let mut settled = false;
    for _ in 0..MAX_PASSES {
        buffer.shape_until_scroll(fonts, false);
        let mut changes = Vec::new();
        for run in buffer.layout_runs() {
            let attributes = buffer.lines[run.line_i].attrs_list();
            let spacing = |place: usize| { let span = attributes.get_span(place); span.letter_spacing_opt.filter(|_| span.metadata != INDENT).map(|spacing| spacing.0) };
            // A line of right-to-left text starts at its right end, and its glyphs are listed from there.
            let end = run.glyphs.iter().map(|glyph| glyph.x + glyph.w).fold(0.0, f32::max);
            let mut moved = 0.0;
            for (index, glyph) in run.glyphs.iter().enumerate() {
                let Some(current) = spacing(glyph.start) else { continue; };
                if run.rtl || glyph.level.is_rtl() { approximate = approximate.or(Some("right-to-left text")); }
                let start = f64::from(if run.rtl { end - glyph.x - glyph.w } else { glyph.x }) + moved;
                let behind: Vec<_> = run.glyphs[index + 1..].iter().take_while(|glyph| spacing(glyph.start).is_none()).collect();
                let (stop, alignment) = stops.behind(start);
                let before = match alignment {
                    TabAlign::Left => 0.0,
                    _ => {
                        approximate = approximate.or(Some("text with centre, right or decimal tab stops"));
                        let point = behind.iter().position(|glyph| alignment == TabAlign::Decimal && run.text.get(glyph.start..glyph.end) == Some(".")).unwrap_or(behind.len());
                        let width: f64 = behind[..point].iter().map(|glyph| f64::from(glyph.w)).sum();
                        // Text that ends exactly at the edge of the frame would be wrapped.
                        SAME_PLACE + if alignment == TabAlign::Center { width / 2.0 } else { width }
                    }
                };
                let mut wanted = (stop - start - before).max(0.0);
                // A tab with nothing behind it needs no room outside the frame.
                if index + 1 == run.glyphs.len() { wanted = wanted.min((available - start).max(0.0)); }
                let change = wanted - f64::from(glyph.w);
                if change.abs() > SAME_PLACE / 4.0 {
                    moved += change;
                    changes.push((run.line_i, glyph.start..glyph.end, current + (change / f64::from(glyph.font_size)) as f32));
                }
            }
        }
        if changes.is_empty() { settled = true; break; }
        for (index, line) in buffer.lines.iter_mut().enumerate() {
            let mut attributes = line.attrs_list().clone();
            for (_, range, spacing) in changes.iter().filter(|(line, ..)| *line == index) {
                let tab = AttrsOwned::new(&attributes.get_span(range.start));
                attributes.add_span(range.clone(), &tab.as_attrs().letter_spacing(*spacing));
            }
            line.set_attrs_list(attributes);
        }
    }
    if !settled { approximate = approximate.or(Some("text with tabs on many wrapped lines")); }
    for (line, align) in buffer.lines.iter_mut().zip(alignments) { line.set_align(align); }
    buffer.shape_until_scroll(fonts, false);
    approximate
}

#[cfg(test)]
mod tests {
    use crate::model::Deck;
    use serde_json::{json, Value};

    /// The words of the only text of a slide as they are drawn: each with the x of its first glyph and the baseline, and the warnings.
    fn drawn(element: Value) -> (Vec<(String, f64, f64)>, Vec<String>) {
        let mut deck = json!({"version":1,"title":"Tabs","width":1280,"height":720,"slides":[{"id":"page","title":"Tabs","background":"FFFFFF","elements":[element],"notes":""}]});
        deck["slides"][0]["elements"][0]["type"] = json!("text");
        let deck: Deck = serde_json::from_value(deck).unwrap();
        let scene = crate::render::render_slide_svg(&deck, 0, false).unwrap();
        let mut words: Vec<(String, f64, f64)> = Vec::new();
        let mut open = false;
        for glyph in &scene.text[0].glyphs {
            let blank = glyph.text.chars().all(char::is_whitespace);
            // A blank at the end of a wrapped line is not laid out.
            open &= words.last().is_some_and(|word| word.2 == glyph.origin[1]);
            if !blank && open { words.last_mut().unwrap().0.push_str(&glyph.text); }
            if !blank && !open { words.push((glyph.text.clone(), glyph.origin[0], glyph.origin[1])); }
            open = !blank;
        }
        (words, scene.warnings.into_iter().filter(|warning| warning.code == super::TAB_APPROXIMATION).map(|warning| warning.message).collect())
    }

    fn text(content: &str, width: f64, format: Value) -> Value {
        json!({"id":"t","x":100,"y":100,"width":width,"height":400,"text":content,"font_size":20,"color":"000000","bold":false,"format":format})
    }

    fn near(actual: f64, expected: f64) { assert!((actual - expected).abs() < 0.2, "{actual} instead of {expected}"); }

    fn on_an_inch(place: f64) { near(place, (place / 96.0).round() * 96.0); }

    #[test]
    fn issue156_a_tab_moves_to_the_next_inch_of_the_text_area_whatever_the_sizes_and_the_wrapping() {
        let (words, warnings) = drawn(text("a\tb\tc", 600.0, json!({})));
        assert_eq!(words.iter().map(|word| word.0.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        near(words[0].1, 0.0); near(words[1].1, 96.0); near(words[2].1, 192.0);
        assert!(warnings.is_empty(), "{warnings:?}");
        // A word that passes a stop goes on to the one behind it, and a tab after a tab is a stop further.
        let (words, _) = drawn(text("wwwwwwwwwwww\tb\t\tc", 900.0, json!({})));
        on_an_inch(words[1].1);
        assert!(words[1].1 > 150.0, "{words:?}");
        near(words[2].1, words[1].1 + 192.0);
        // Runs of other sizes do not move the stops.
        let runs = |sizes: [f64; 3]| json!({"paragraphs":[{"runs":[{"text":"a","style":{"font_size":sizes[0]}},{"text":"\t","style":{"font_size":sizes[1]}},{"text":"b","style":{"font_size":sizes[2]}}]}]});
        for sizes in [[12.0, 40.0, 20.0], [40.0, 8.0, 12.0]] {
            let (words, warnings) = drawn(text("a\tb", 600.0, runs(sizes)));
            near(words[1].1, 96.0);
            assert!(warnings.is_empty(), "{warnings:?}");
        }
        // Stops count from the start of the line that the tab is on, also after a wrap.
        let (words, _) = drawn(text("mmmmmmmmmm mmmm\tx", 200.0, json!({})));
        assert!(words.len() == 3 && words[1].1 == 0.0 && words[1].2 > words[0].2 && words[2].2 == words[1].2, "{words:?}");
        near(words[2].1, 96.0);
        // Each paragraph starts again.
        let (words, _) = drawn(text("a\tb\nc\td", 600.0, json!({})));
        near(words[1].1, 96.0); near(words[3].1, 96.0);
        assert!(words[3].2 > words[1].2);
    }

    #[test]
    fn issue156_a_paragraph_uses_its_own_tab_stops_and_then_whole_inches() {
        let tabs = |stops: Value| json!({"paragraphs":[{"tabs":stops,"runs":[{"text":"a\tb\tc"}]}]});
        let (words, warnings) = drawn(text("a\tb\tc", 600.0, tabs(json!([{"position":1428750}]))));
        near(words[1].1, 150.0); near(words[2].1, 192.0);
        assert!(warnings.is_empty(), "{warnings:?}");
        // A right-aligned stop ends the text there; it is drawn, and reported as an approximation.
        let right = json!({"paragraphs":[{"tabs":[{"position":2857500,"alignment":"right"}],"runs":[{"text":"a\tlonger"}]}]});
        let (words, warnings) = drawn(text("a\tlonger", 300.0, right));
        let (alone, _) = drawn(text("longer", 300.0, json!({"alignment":"right"})));
        near(words[1].1, alone[0].1);
        near(words[1].2, words[0].2);
        assert!(warnings.len() == 1 && warnings[0].contains("tab stops"), "{warnings:?}");
        // The left margin of a hanging first line is where typed list numbers put their text.
        let hanging = json!({"paragraphs":[{"margin_left":457200,"indent":-457200,"runs":[{"text":"1.\titem"}]}]});
        let (words, _) = drawn(text("1.\titem", 600.0, hanging));
        near(words[1].1, 48.0);
    }

    #[test]
    fn issue156_measuring_places_tabs_as_drawing_does() {
        for (content, width, format) in [
            ("a\tb\tc", 600.0, json!({})),
            ("one two three four five six\tseven eight nine", 200.0, json!({})),
            ("a\tb", 600.0, json!({"alignment":"center"})),
            ("a\tb", 600.0, json!({"bullet":"bullet"})),
            ("a\tb", 600.0, json!({"paragraphs":[{"tabs":[{"position":2857500}],"runs":[{"text":"a\tb"}]}]})),
        ] {
            let element = { let mut element = text(content, width, format); element["type"] = json!("text"); element };
            let deck: Deck = serde_json::from_value(json!({"version":1,"title":"Tabs","width":1280,"height":720,"slides":[{"id":"page","title":"Tabs","background":"FFFFFF","elements":[element],"notes":""}]})).unwrap();
            let measured = crate::layout::measure_layout(&deck).unwrap().measurements.remove(0);
            let glyphs = &crate::render::render_slide_svg(&deck, 0, false).unwrap().text;
            let glyphs = &glyphs[0].glyphs;
            let lines: std::collections::BTreeSet<_> = glyphs.iter().map(|glyph| glyph.origin[1].to_bits()).collect();
            assert_eq!(measured.lines, lines.len(), "{content}");
            assert!(!measured.overflow, "{content}");
            // The widest line reaches as far as its last glyph is drawn, counted from where its first one starts.
            let widest = lines.iter().map(|line| {
                let line: Vec<_> = glyphs.iter().filter(|glyph| glyph.origin[1].to_bits() == *line).collect();
                line.iter().map(|glyph| glyph.origin[0] + glyph.width).fold(0.0, f64::max) - line.iter().map(|glyph| glyph.origin[0]).fold(f64::INFINITY, f64::min)
            }).fold(0.0, f64::max);
            assert!(f64::from(measured.measured_width) >= widest - 1.0 && f64::from(measured.measured_width) <= widest + 25.0, "{content}: {} {widest}", measured.measured_width);
        }
    }

    #[test]
    fn issue156_tabs_that_are_not_surely_where_powerpoint_puts_them_are_reported() {
        for (format, expected) in [
            (json!({"alignment":"center"}), "not left-aligned"),
            (json!({"alignment":"right"}), "not left-aligned"),
            (json!({"alignment":"justify"}), "not left-aligned"),
            (json!({"paragraphs":[{"tabs":[{"position":2857500,"alignment":"decimal"}],"runs":[{"text":"a\tb"}]}]}), "decimal"),
        ] {
            let (words, warnings) = drawn(text("a\tb", 600.0, format));
            assert_eq!(words.len(), 2, "{expected}");
            assert!(warnings.len() == 1 && warnings[0].contains(expected), "{expected}: {warnings:?}");
        }
        // Many lines that each change where the next one wraps: bounded work, and either settled or reported.
        let long = "word\tand ".repeat(400);
        let (words, warnings) = drawn(json!({"id":"t","x":100,"y":0,"width":130,"height":700,"text":long.trim_end(),"font_size":8,"color":"000000","bold":false}));
        assert!(!words.is_empty() && warnings.len() <= 1, "{warnings:?}");
    }

    #[test]
    fn issue156_a_tab_at_the_end_of_a_text_does_not_make_it_overflow() {
        let (words, _) = drawn(text("a\t", 40.0, json!({})));
        assert_eq!(words.len(), 1);
        let deck: Deck = serde_json::from_value(json!({"version":1,"title":"Tabs","width":1280,"height":720,"slides":[{"id":"page","title":"Tabs","background":"FFFFFF","elements":[
            {"type":"text","id":"t","x":100,"y":100,"width":40,"height":40,"text":"a\t","font_size":20,"color":"000000","bold":false}],"notes":""}]})).unwrap();
        assert!(!crate::layout::measure_layout(&deck).unwrap().measurements[0].overflow);
        assert!(crate::render::render_slide_svg(&deck, 0, false).unwrap().warnings.iter().all(|warning| warning.code != "TEXT_OVERFLOW"));
    }
}
