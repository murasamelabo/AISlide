//! One paragraph as lines of glyphs, for measuring and for drawing alike.
//!
//! PowerPoint starts the lines of a paragraph at its left margin and moves the first one by the indent. A bullet stands where the first
//! line would start then, and the text behind it goes on to the margin, so that the lines of a list item begin below each other and not
//! below the bullet. Only a bullet that is wider than this room pushes its text further.
use crate::{design::Theme, model::{TextAlign, TextFormat}, rich_text::{RichParagraph, RunStyle}};
use cosmic_text::{Align, Attrs, Buffer, Family, FontSystem, LayoutGlyph, Metrics, Shaping, Style, Wrap};

/// The metadata of the glyph that moves the first line. It is no part of the text; a glyph of the text has the index of its run instead.
pub(crate) const INDENT: usize = usize::MAX;
/// A no-break space keeps the first word on the line that it moves, and justified text does not stretch it.
const SPACER: &str = "\u{a0}";
/// So small that the space's own width does not count: its letter spacing alone makes it as wide as the first line has to move.
const SPACER_SIZE: f32 = 0.01;

/// The bullet or the number of a list item. It looks like the first run of its paragraph, but for a color that the paragraph gives it.
pub(crate) struct Marker {
    /// With the space that separates it from the text for a reader of the PDF.
    pub text: String,
    pub style: RunStyle,
    pub family: String,
    pub glyphs: Vec<LayoutGlyph>,
    /// Its place in the text area.
    pub left: f64,
    width: f64,
}

pub(crate) struct Lines {
    pub buffer: Buffer,
    /// What `buffer` holds, for the places that its glyphs name.
    pub text: String,
    /// The place of `buffer` in the text area.
    pub margin: f64,
    pub marker: Option<Marker>,
    /// The style and the font of each run.
    pub styles: Vec<RunStyle>,
    pub families: Vec<String>,
    /// The largest font size, and the height of a line.
    pub size: f64,
    pub line_height: f64,
    /// The margin or the bullet leaves no room for text.
    pub exhausted: bool,
    /// Where tabs are drawn, but not surely in PowerPoint's places.
    pub approximate_tabs: Option<&'static str>,
}

fn attributes<'a>(fonts: &FontSystem, style: &RunStyle, family: &'a str, size: f64, line_height: f64) -> Attrs<'a> {
    let italic = style.italic.unwrap_or(false);
    Attrs::new().family(Family::Name(family)).weight(crate::fonts::weight(fonts, family, style.bold.unwrap_or(false), italic))
        .style(if italic { Style::Italic } else { Style::Normal }).metrics(Metrics::new(style.font_size.unwrap_or(size) as f32, line_height as f32))
}

impl Marker {
    fn new(fonts: &mut FontSystem, marker: &str, paragraph: &RichParagraph, frame: &RunStyle, size: f64, line_height: f64, left: f64, theme: &Theme) -> Self {
        let mut style = frame.clone();
        if let Some(first) = paragraph.runs.iter().find(|run| !run.text.is_empty()) { style.overlay(&first.style); }
        // PowerPoint underlines, raises and highlights the text of an item, but not its bullet.
        let style = RunStyle { underline: None, baseline: None, highlight: None, color: paragraph.bullet_color.clone().or(style.color), ..style };
        let family = crate::fonts::requested_family(marker, style.font_family.as_deref(), theme).to_owned();
        let text = format!("{marker} ");
        let look = attributes(fonts, &style, &family, size, line_height);
        let mut buffer = Buffer::new(fonts, Metrics::new(style.font_size.unwrap_or(size) as f32, line_height as f32));
        buffer.set_wrap(Wrap::None);
        buffer.set_rich_text([(text.as_str(), look.clone())], &look, Shaping::Advanced, None);
        buffer.shape_until_scroll(fonts, false);
        let glyphs: Vec<_> = buffer.layout_runs().flat_map(|run| run.glyphs.to_vec()).collect();
        let width = glyphs.iter().filter(|glyph| glyph.start < marker.len()).map(|glyph| f64::from(glyph.x + glyph.w)).fold(0.0, f64::max);
        Self { text, style, family, glyphs, left, width }
    }
}

impl Lines {
    /// Lays a paragraph out in a text area of `width`. `frame` is the style of its text element and `align` how the lines are placed: a
    /// measurement asks for how wide they are, and leaves it out.
    pub(crate) fn new(fonts: &mut FontSystem, paragraph: &RichParagraph, marker: Option<&str>, format: &TextFormat, frame: &RunStyle, size: f64, width: f64, align: Option<Align>, theme: &Theme) -> Self {
        let styles: Vec<_> = paragraph.runs.iter().map(|run| { let mut style = frame.clone(); style.overlay(&run.style); style }).collect();
        let families: Vec<_> = paragraph.runs.iter().zip(&styles).map(|(run, style)| crate::fonts::requested_family(&run.text, style.font_family.as_deref(), theme).to_owned()).collect();
        let (largest, line_height) = crate::rich_text::paragraph_metrics(&styles, size, paragraph.line_spacing, format.line_reduction());
        let (margin, indent) = crate::rich_text::paragraph_indents(paragraph, format, size);
        let margin = f64::from(margin) / 9525.0;
        let start = (margin + f64::from(indent) / 9525.0).max(0.0);
        let mut marker = marker.map(|marker| Marker::new(fonts, marker, paragraph, frame, size, line_height, start, theme));
        let first = marker.as_ref().map_or(start, |marker| margin.max(start + marker.width));
        // The bullet of a line that is centred or ends at the right edge is a part of that line.
        let inside = marker.is_some() && matches!(paragraph.alignment.unwrap_or(format.alignment), TextAlign::Center | TextAlign::Right);
        let moved = if paragraph.runs.iter().all(|run| run.text.is_empty()) { 0.0 } else { first - if inside { start } else { margin } };
        let available = width - margin;

        let lead = attributes(fonts, styles.first().unwrap_or(frame), families.first().unwrap_or(&theme.fonts.minor), size, line_height);
        let spacer = (moved.abs() > 0.01).then_some(SPACER);
        let mut pieces = Vec::new();
        if let Some(spacer) = spacer { pieces.push((spacer, lead.clone().metrics(Metrics::new(SPACER_SIZE, line_height as f32)).letter_spacing(moved as f32 / SPACER_SIZE).metadata(INDENT))); }
        for (index, ((run, style), family)) in paragraph.runs.iter().zip(&styles).zip(&families).enumerate() {
            pieces.extend(crate::tabs::pieces(&run.text, attributes(fonts, style, family, size, line_height).metadata(index)));
        }
        let text: String = spacer.into_iter().chain(paragraph.runs.iter().map(|run| run.text.as_str())).collect();
        let mut buffer = Buffer::new(fonts, Metrics::new(largest as f32, line_height as f32));
        buffer.set_size(Some(available.max(1.0) as f32), None);
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_rich_text(pieces, &lead, Shaping::Advanced, align);
        buffer.shape_until_scroll(fonts, false);
        let approximate_tabs = if paragraph.runs.iter().any(|run| run.text.contains('\t')) { crate::tabs::place(fonts, &mut buffer, paragraph, format, size) } else { None };
        if let (Some(marker), true) = (marker.as_mut(), inside) {
            let spacer = buffer.layout_runs().next().and_then(|run| run.glyphs.iter().find(|glyph| glyph.metadata == INDENT).map(|glyph| f64::from(glyph.x)));
            marker.left = margin + spacer.unwrap_or(0.0);
        }
        Self { buffer, text, margin, marker, styles, families, size: largest, line_height, exhausted: available <= 0.0 || first > width, approximate_tabs }
    }
}

#[cfg(test)]
mod tests {
    use super::Lines;
    use crate::{design::Theme, model::{Deck, TextFormat}, rich_text::{markers, RichParagraph, RunStyle}};
    use serde_json::{json, Value};

    const CONTENT: &str = "Regional team review of the quarter with a title that needs several lines";

    fn page(text: &str, width: f64, format: Value) -> Deck {
        serde_json::from_value(json!({"version":1,"title":"Lists","width":1280,"height":720,"slides":[{"id":"page","title":"Lists","background":"FFFFFF","notes":"","elements":[
            {"type":"text","id":"text","x":100,"y":20,"width":width,"height":680,"text":text,"font_size":20,"color":"000000","bold":false,"format":format}]}]})).unwrap()
    }

    #[derive(Debug)]
    struct Word { text: String, left: f64, right: f64 }

    /// The words of each line as they are drawn, with their places in the text area.
    fn lines(deck: &Deck) -> Vec<Vec<Word>> {
        let scene = crate::render::render_slide_svg(deck, 0, false).unwrap();
        let mut lines: Vec<(f64, Vec<Word>)> = Vec::new();
        let mut open = false;
        for glyph in &scene.text[0].glyphs {
            if lines.last().is_none_or(|line| line.0 != glyph.origin[1]) { lines.push((glyph.origin[1], Vec::new())); open = false; }
            let words = &mut lines.last_mut().unwrap().1;
            let blank = glyph.text.chars().all(char::is_whitespace);
            let right = glyph.origin[0] + glyph.width;
            if !blank && open { let word = words.last_mut().unwrap(); word.text.push_str(&glyph.text); word.right = right; }
            if !blank && !open { words.push(Word { text: glyph.text.clone(), left: glyph.origin[0], right }); }
            open = !blank;
        }
        lines.into_iter().map(|line| line.1).collect()
    }

    fn near(actual: f64, expected: f64) { assert!((actual - expected).abs() < 0.2, "{actual} instead of {expected}"); }

    fn paragraphs(list: Value) -> Vec<RichParagraph> { serde_json::from_value(list).unwrap() }

    #[test]
    fn the_lines_of_an_item_start_below_its_text_and_not_below_its_bullet() {
        for (list, sign, start, margin) in [("bullet", "\u{2022}", 6.0, 20.0), ("numbered", "1.", 0.0, 30.0)] {
            for format in [json!({"bullet":list}), json!({"paragraphs":[{"bullet":list,"runs":[{"text":CONTENT}]}]})] {
                let lines = lines(&page(CONTENT, 240.0, format));
                assert!(lines.len() > 2 && lines[0][0].text == sign && lines[0][1].text == "Regional", "{lines:?}");
                near(lines[0][0].left, start);
                near(lines[0][1].left, margin);
                for line in &lines[1..] { near(line[0].left, margin); }
                assert!(lines.iter().flatten().all(|word| word.right <= 240.1), "{lines:?}");
            }
        }
    }

    #[test]
    fn a_level_is_one_and_a_half_font_sizes_further_in_unless_the_paragraph_states_its_place() {
        let list = json!([
            {"bullet":"bullet","runs":[{"text":"One"}]},
            {"bullet":"bullet","level":1,"runs":[{"text":"Two"}]},
            {"bullet":"numbered","level":2,"runs":[{"text":"Three"}]},
            {"level":1,"runs":[{"text":"Four"}]},
            {"bullet":"bullet","level":3,"margin_left":381000,"indent":-190500,"runs":[{"text":"Five"}]},
            {"bullet":"numbered","margin_left":190500,"runs":[{"text":"Six"}]},
        ]);
        let lines = lines(&page("One\nTwo\nThree\nFour\nFive\nSix", 400.0, json!({"paragraphs":list})));
        let places: Vec<Vec<f64>> = lines.iter().map(|line| line.iter().map(|word| word.left).collect()).collect();
        // The last one has less room than a number has by default. It starts at the edge of the text area and not outside.
        for (places, expected) in places.iter().zip([&[6.0, 20.0][..], &[36.0, 50.0], &[60.0, 90.0], &[30.0], &[20.0, 40.0], &[0.0, 20.0]]) {
            assert_eq!(places.len(), expected.len(), "{lines:?}");
            for (place, expected) in places.iter().zip(expected) { near(*place, *expected); }
        }
    }

    #[test]
    fn a_number_wider_than_its_room_moves_the_text_of_its_own_line_only() {
        let list = json!([{"bullet":"numbered","number_start":1000,"margin_left":190500,"indent":-190500,"runs":[{"text":CONTENT}]}]);
        let lines = lines(&page(CONTENT, 240.0, json!({"paragraphs":list})));
        near(lines[0][0].left, 0.0);
        assert!(lines[0][0].text == "1000." && lines[0][0].right > 40.0, "{lines:?}");
        near(lines[0][1].left, lines[0][0].right);
        for line in &lines[1..] { near(line[0].left, 20.0); }
        // Two digits and parentheses fit into the room of a number.
        for (numbering, start) in [("arabicPeriod", 99), ("arabicParenBoth", 9), ("alphaUcPeriod", 26), ("romanLcPeriod", 7)] {
            let list = json!([{"bullet":"numbered","numbering":numbering,"number_start":start,"runs":[{"text":CONTENT}]}]);
            let lines = self::lines(&page(CONTENT, 240.0, json!({"paragraphs":list})));
            near(lines[0][1].left, 30.0);
            assert!(lines[0][0].right < 30.0, "{lines:?}");
        }
    }

    #[test]
    fn an_indent_moves_the_first_line_only() {
        let emu = |pixels: f64| (pixels * 9525.0) as i64;
        for (margin, indent, first) in [(36.0, -36.0, 0.0), (36.0, -12.0, 24.0), (20.0, 16.0, 36.0), (0.0, 30.0, 30.0), (10.0, -40.0, 0.0), (24.0, 0.0, 24.0)] {
            let lines = lines(&page(CONTENT, 240.0, json!({"paragraphs":[{"margin_left":emu(margin),"indent":emu(indent),"runs":[{"text":CONTENT}]}]})));
            assert!(lines.len() > 2, "{lines:?}");
            near(lines[0][0].left, first);
            for line in &lines[1..] { near(line[0].left, margin); }
        }
        // A number that was typed, with a tab behind it, hangs like one of a list.
        let typed = format!("1.\t{CONTENT}");
        let lines = lines(&page(&typed, 240.0, json!({"paragraphs":[{"margin_left":285750,"indent":-285750,"runs":[{"text":typed}]}]})));
        near(lines[0][0].left, 0.0);
        near(lines[0][1].left, 30.0);
        for line in &lines[1..] { near(line[0].left, 30.0); }
    }

    #[test]
    fn aligned_lines_keep_to_the_room_behind_the_margin() {
        for (list, start, margin) in [("none", 0.0, 0.0), ("bullet", 6.0, 20.0), ("numbered", 0.0, 30.0)] {
            for alignment in ["center", "right", "justify"] {
                let lines = lines(&page(CONTENT, 240.0, json!({"alignment":alignment,"bullet":list})));
                let context = format!("{list} {alignment}: {lines:?}");
                let edges = |line: &[Word]| (line[0].left, line[line.len() - 1].right);
                let text = &lines[0][usize::from(list != "none")..];
                // The bullet of a centred or right-aligned line stands as far in front of the text as in a list on the left.
                if list != "none" && alignment != "justify" { assert!((text[0].left - lines[0][0].left - (margin - start)).abs() < 0.2, "{context}"); }
                for (index, line) in lines.iter().enumerate() {
                    let (left, right) = edges(line);
                    match alignment {
                        "center" => assert!(((left + right) / 2.0 - (margin + 240.0) / 2.0).abs() < 0.2, "{context}"),
                        "right" => assert!((right - 240.0).abs() < 0.2, "{context}"),
                        _ => {
                            let left = if index == 0 { edges(text).0 } else { left };
                            assert!((left - margin).abs() < 0.2 && (index + 1 == lines.len() || (right - 240.0).abs() < 0.2), "{context}");
                        }
                    }
                }
            }
        }
    }

    /// A line behind a line break starts at the margin of its paragraph. It has no space before it, and the space after the paragraph follows its
    /// last line.
    #[test]
    fn a_line_break_starts_a_line_of_the_same_paragraph() {
        let spacing = json!({"kind":"points","value":900});
        let item = |text: &str| json!({"bullet":"numbered","level":1,"alignment":"left","space_before":spacing,"space_after":spacing,"runs":[{"text":text}]});
        let text = "One\nmore\nand more\nTwo";
        let deck = page(text, 400.0, json!({"paragraphs":[item("One"), {"continued":true,"runs":[{"text":"more"}]}, {"continued":true,"space_before":spacing,"level":4,"alignment":"right","runs":[{"text":"and more","style":{"bold":true}}]}, item("Two")]}));
        let lines = lines(&deck);
        assert_eq!(lines.iter().map(|line| line.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>(), ["1. One", "more", "and more", "2. Two"]);
        for (line, first) in lines.iter().zip([1, 0, 0, 1]) { near(line[first].left, 60.0); }
        let scene = crate::render::render_slide_svg(&deck, 0, false).unwrap();
        let mut tops: Vec<f64> = scene.text[0].glyphs.iter().map(|glyph| glyph.origin[1]).collect();
        tops.dedup();
        // The spaces are 12 pixels high each, and a line is 23.
        for (pair, expected) in tops.windows(2).zip([23.0, 23.0, 47.0]) { near(pair[1] - pair[0], expected); }
        let measured = crate::layout::measure_layout(&deck).unwrap();
        // Above the first paragraph and below the last one no space is left.
        near(f64::from(measured.measurements[0].measured_height), 4.0 * 23.0 + 2.0 * 12.0);
    }

    #[test]
    fn a_list_is_measured_as_it_is_drawn() {
        let items = [CONTENT, "Short", "", CONTENT];
        let text = items.join("\n");
        for width in [170.0, 250.0, 420.0] {
            for (list, level) in [("none", 0), ("none", 2), ("bullet", 0), ("bullet", 1), ("numbered", 0), ("numbered", 1)] {
                for alignment in ["left", "center", "right", "justify"] {
                    let list: Vec<_> = items.iter().map(|item| json!({"bullet":list,"level":level,"alignment":alignment,"runs":[{"text":item}]})).collect();
                    let deck = page(&text, width, json!({"paragraphs":list}));
                    let drawn = lines(&deck);
                    let measured = crate::layout::measure_layout(&deck).unwrap();
                    let measured = &measured.measurements[0];
                    // The empty paragraph has a line without a word.
                    assert!(!measured.overflow && measured.lines == drawn.len() + 1, "{width} {list:?}: {} lines measured, {} drawn", measured.lines, drawn.len());
                    if alignment == "left" { near(f64::from(measured.measured_width), drawn.iter().flatten().map(|word| word.right).fold(0.0, f64::max)); }
                }
            }
        }
    }

    #[test]
    fn a_bullet_looks_like_the_first_run_but_is_neither_underlined_nor_raised_nor_highlighted() {
        let (format, theme) = (TextFormat::default(), Theme::default());
        let paragraph = &paragraphs(json!([{"bullet":"bullet","runs":[
            {"text":"","style":{"color":"00FF00"}},
            {"text":"Item","style":{"font_size":12,"color":"CC0000","bold":true,"italic":true,"underline":true,"highlight":"FFFF00","baseline":30000}},
            {"text":" and more","style":{"font_size":30}}]}]))[0];
        let laid_out = Lines::new(&mut crate::fonts::system(), paragraph, Some("\u{2022}"), &format, &RunStyle::frame(20.0, "@dk1", false, &format), 20.0, 400.0, None, &theme);
        let marker = laid_out.marker.unwrap();
        let style = &marker.style;
        assert_eq!((style.font_size, style.color.as_deref(), style.bold, style.italic), (Some(12.0), Some("CC0000"), Some(true), Some(true)));
        assert_eq!((style.underline, style.highlight.as_deref(), style.baseline), (None, None, None));
        assert!(!marker.glyphs.is_empty() && marker.glyphs.iter().all(|glyph| glyph.font_size == 12.0));
        // The largest run gives the height of the line.
        assert_eq!(laid_out.size, 30.0);
    }

    #[test]
    fn a_bullet_has_the_color_of_its_paragraph_and_the_words_keep_theirs() {
        let (format, theme) = (TextFormat::default(), Theme::default());
        for bullet in ["bullet", "numbered"] {
            let paragraph = &paragraphs(json!([{"bullet":bullet,"bullet_color":"@accent2","runs":[{"text":"Item","style":{"color":"CC0000"}}]}]))[0];
            let laid_out = Lines::new(&mut crate::fonts::system(), paragraph, Some("\u{2022}"), &format, &RunStyle::frame(20.0, "@dk1", false, &format), 20.0, 400.0, None, &theme);
            assert_eq!(laid_out.marker.unwrap().style.color.as_deref(), Some("@accent2"), "{bullet}");
            assert_eq!(laid_out.styles[0].color.as_deref(), Some("CC0000"), "{bullet}");
        }
    }

    #[test]
    fn a_number_goes_on_from_the_one_before_it_on_its_level() {
        let shown = |list: Value| markers(&paragraphs(list), &TextFormat::default()).into_iter().map(Option::unwrap_or_default).collect::<Vec<_>>();
        let item = |text: &str, bullet: &str, level: u8| json!({"bullet":bullet,"level":level,"runs":[{"text":text}]});
        let (number, bullet, plain) = (|text, level| item(text, "numbered", level), |text, level| item(text, "bullet", level), |text, level| item(text, "none", level));
        // Text in front of a list is not counted, and text at its level ends it.
        assert_eq!(shown(json!([plain("Heading", 0), number("a", 0), number("b", 0), plain("Text", 0), number("c", 0), bullet("d", 0), number("e", 0)])), ["", "1.", "2.", "", "1.", "\u{2022}", "1."]);
        // An empty paragraph shows neither a number nor a bullet and is not counted.
        assert_eq!(shown(json!([number("a", 0), number("", 0), number("b", 0), bullet("", 0), bullet("c", 0)])), ["1.", "", "2.", "", "\u{2022}"]);
        // Deeper levels count on their own and start again behind an item of a higher one.
        assert_eq!(shown(json!([number("a", 0), number("b", 1), number("c", 1), bullet("d", 1), plain("e", 1), number("f", 0), number("g", 1), number("h", 0)])), ["1.", "1.", "2.", "\u{2022}", "", "2.", "1.", "3."]);
        // Another way of numbering or another first number starts a list as well.
        let list = |numbering: &str, start: Value| json!({"bullet":"numbered","numbering":numbering,"number_start":start,"runs":[{"text":"x"}]});
        assert_eq!(shown(json!([list("arabicPeriod", json!(null)), list("arabicPeriod", json!(1)), list("alphaLcPeriod", json!(1)), list("alphaLcPeriod", json!(1)), list("arabicPeriod", json!(1)), list("arabicPeriod", json!(4)), list("arabicPeriod", json!(4)), list("arabicPlain", json!(7)), list("arabicParenBoth", json!(8)), list("romanUcPeriod", json!(9))])),
            ["1.", "2.", "a.", "b.", "1.", "4.", "5.", "7", "(8)", "IX."]);
        // What stands behind a line break belongs to the paragraph before it, and the list goes on. A number stands at the first line, even
        // where that has no words.
        let goes_on = |text: &str| json!({"continued":true,"bullet":"bullet","level":2,"runs":[{"text":text}]});
        assert_eq!(shown(json!([number("a", 0), goes_on("b"), goes_on("c"), number("d", 0), number("", 0), goes_on("e"), number("", 0), goes_on(""), number("f", 0)])), ["1.", "", "", "2.", "3.", "", "", "", "4."]);
        // A text element with a bullet of its own gives it to every line.
        let format: TextFormat = serde_json::from_value(json!({"bullet":"numbered"})).unwrap();
        assert_eq!(markers(&paragraphs(json!([{"runs":[{"text":"a"}]}, {"bullet":"none","runs":[{"text":"b"}]}, {"runs":[{"text":"c"}]}])), &format), [Some("1.".to_owned()), None, Some("1.".to_owned())]);
    }
}
