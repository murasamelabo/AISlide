use crate::{canvas::USUAL, design::{Design, Master, SlideLayout, Theme, ThemeFonts, COLOR_KEYS}, design_tokens::Surface, fields::{PRESET_FOOTER, PRESET_NUMBER}, model::{Deck, Element, Placeholder, PlaceholderKind, TextAlign, TextFormat}, preset_stages::{ink, manner, on_accent, pale, picture_place, Kind, Voice, NUMBER_FIRST}, Error, Result};
use crate::composition::PicturePlace;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize)]
pub struct Region { pub layout_id: String, pub name: String, pub x: f64, pub y: f64, pub width: f64, pub height: f64 }
#[derive(Clone, Debug, Serialize)]
pub struct Rules { pub margin: f64, pub gutter: f64, pub heading_size: f64, pub body_size: f64, pub regions: Vec<Region> }
#[derive(Clone, Debug, Serialize)]
pub struct Preset {
    pub id: String, pub name: String,
    /// Whether a new deck gets it for which no preset is named.
    #[serde(skip_serializing_if = "std::ops::Not::not")] pub default: bool,
    pub rules: Rules, pub design: Design,
}

/// Generation of the preset templates. A deck keeps the one it was made with until a preset is applied again; both are recognized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Version {
    /// Seven layouts, with a cover and a section layout that carry little more than text.
    First,
    /// The same content layouts, new layouts for cover, section, statement, closing and title-only slides, and a footer and slide number.
    Second,
}

struct Style {
    id: &'static str, name: &'static str, margin: f64, gutter: f64, heading: f64, body: f64,
    major: &'static str, minor: &'static str, east_asian: &'static str, colors: [&'static str; 12],
}

const STYLES: [Style; 7] = [
    Style { id: "public", name: "Civic clarity", margin: 64.0, gutter: 48.0, heading: 42.0, body: 26.0, major: "Noto Sans JP", minor: "Noto Sans JP", east_asian: "Noto Sans JP", colors: ["1A1A1C","FFFFFF","414448","F1F5F9","0017C1","007A4D","B54434","987100","52626C","87536B","0017C1","69469B"] },
    Style { id: "minimal", name: "Minimal space", margin: 96.0, gutter: 56.0, heading: 40.0, body: 24.0, major: "Noto Sans JP", minor: "Noto Sans JP", east_asian: "Noto Sans JP", colors: ["242628","FFFFFF","555A5C","F3F5F5","007A74","AD475A","476C9B","947400","686E56","895D89","0066A3","76518A"] },
    Style { id: "stylish", name: "Studio editorial", margin: 72.0, gutter: 40.0, heading: 48.0, body: 24.0, major: "Bahnschrift", minor: "Noto Sans JP", east_asian: "Noto Sans JP", colors: ["202124","FFFFFF","4D5356","EDF3F4","006B68","A83965","325E9A","8C7000","5B6D3E","9C573C","0066A3","76518A"] },
    Style { id: "pop", name: "Color play", margin: 56.0, gutter: 32.0, heading: 48.0, body: 26.0, major: "Noto Sans JP", minor: "Noto Sans JP", east_asian: "Noto Sans JP", colors: ["242735","FFFFFF","535665","FFF2F6","C72B67","006B64","1261A0","947100","6A4DAD","B64722","1261A0","734C8C"] },
    Style { id: "dynamic", name: "Bold momentum", margin: 48.0, gutter: 40.0, heading: 60.0, body: 26.0, major: "Bahnschrift", minor: "Noto Sans JP", east_asian: "Noto Sans JP", colors: ["151515","FFFFFF","4F5357","F0F2F4","C92D32","006C67","1A589A","927000","586E34","9B4775","1A589A","76518A"] },
    Style { id: "trust", name: "Trusted report", margin: 72.0, gutter: 48.0, heading: 42.0, body: 26.0, major: "Segoe UI", minor: "Noto Sans JP", east_asian: "Noto Sans JP", colors: ["1D2935","FFFFFF","465567","EDF3F8","1D5093","00786B","B33D4B","9A6600","526D43","815781","1D5093","76518A"] },
    Style { id: "luxury", name: "Quiet prestige", margin: 104.0, gutter: 64.0, heading: 44.0, body: 24.0, major: "Yu Mincho", minor: "Yu Gothic", east_asian: "Yu Mincho", colors: ["20221F","FFFFFF","53594F","F3F4F1","7A6435","355A4A","765465","456B7D","786337","725D53","355A4A","765465"] },
];

/// How the cards, tiles and messages of a design look, and the radius of their corners.
pub(crate) fn surface(id: &str) -> (Surface, f64) {
    match id {
        "minimal" | "luxury" => (Surface::Open, 0.0),
        "stylish" => (Surface::Outline, 2.0),
        "dynamic" => (Surface::Header, 0.0),
        "trust" => (Surface::Tint, 6.0),
        "pop" => (Surface::Tint, 24.0),
        _ => (Surface::Tint, 10.0),
    }
}

/// The look of the cards on slides of `design` that are `height` px high: that of its preset, which its master still names when a template was
/// changed, and the plain one of a deck without a preset.
pub(crate) fn surface_of(design: Option<&Design>, height: f64) -> (Surface, f64) {
    let (surface, radius) = surface(design.and_then(style_of).map_or("", |style| style.id));
    (surface, (radius * height / 720.0).round())
}

fn style_of(design: &Design) -> Option<&'static Style> {
    let master = design.masters.iter().find(|master| master.id == "preset-master")?;
    STYLES.iter().find(|style| style.name == master.name)
}

pub(crate) fn is_of(design: &Design, id: &str) -> bool { name_of(design) == Some(id) }

/// The preset that a design was made from, also when a color or a template was changed since.
pub(crate) fn name_of(design: &Design) -> Option<&'static str> { style_of(design).map(|style| style.id) }

/// The design of the preset that this one was made from, without what somebody has changed since.
pub(crate) fn unchanged(design: &Design) -> Option<Design> { Some(build(style_of(design)?, Version::Second).ok()?.design) }

fn rectangle(id: &str, bounds: [f64; 4], fill: &str) -> Element {
    Element::Rect { visual: None, id: id.into(), x: bounds[0], y: bounds[1], width: bounds[2], height: bounds[3], fill: fill.into() }
}

fn text(id: &str, bounds: [f64; 4], size: f64, value: &str, kind: PlaceholderKind, index: u32) -> Element {
    Element::Text { visual: None, id: id.into(), x: bounds[0], y: bounds[1], width: bounds[2], height: bounds[3], text: value.into(), font_size: size, color: "@dk1".into(), bold: kind == PlaceholderKind::Title,
        format: TextFormat { font_family: Some(if kind == PlaceholderKind::Title { "@major" } else { "@minor" }.into()), placeholder: Some(Placeholder { kind, index }), ..Default::default() } }
}

fn layout(id: &str, name: &str, background: Option<&str>, elements: Vec<Element>) -> SlideLayout {
    SlideLayout { id: format!("preset-{id}"), name: name.into(), master_id: "preset-master".into(), source_id: None, background: background.map(str::to_owned), hide_master_graphics: None, elements }
}

/// Geometry a preset shares between its layouts and design tokens.
pub(crate) struct Geometry { pub version: Version, pub id: &'static str, pub margin: f64, pub gutter: f64, pub heading: f64, pub body: f64, pub body_top: f64 }

fn geometry(style: &Style, version: Version) -> Geometry {
    Geometry { version, id: style.id, margin: style.margin, gutter: style.gutter, heading: style.heading, body: style.body,
        body_top: if style.id == "dynamic" { 208.0 } else { 192.0 } }
}

/// Geometry of the preset whose unmodified master and layouts the design carries.
pub(crate) fn recognize(design: &Design) -> Option<Geometry> { Some(recognize_on(design, USUAL)?.0) }

/// The same for a deck whose page has another size: the geometry on the usual page, and the page that the templates are made for. They came to that of
/// the deck with it, or `resize_canvas` has kept them as they were.
pub(crate) fn recognize_on(design: &Design, page: (u32, u32)) -> Option<(Geometry, (u32, u32))> {
    let pages = [USUAL, page];
    pages[..if page == USUAL { 1 } else { 2 }].iter().find_map(|page| {
        let (preset, version) = identify_on(design, *page).ok().flatten()?;
        STYLES.iter().find(|style| style.id == preset.id).map(|style| (geometry(style, version), *page))
    })
}

/// Geometry of the preset that a design comes from, also where somebody has changed its templates since, and its layout for content slides: as long as
/// every text of a composed slide has a place in the layouts that holds a line of some words.
pub(crate) fn recognize_edited(design: &Design) -> Option<(Geometry, &SlideLayout)> {
    let style = style_of(design)?;
    let made = build(style, Version::Second).ok()?.design;
    let own = |id: &str| design.layouts.iter().find(|layout| layout.id == id && layout.master_id == "preset-master");
    let content = own("preset-title-only")?;
    // A slide with a picture is drawn where its layout is not there any more.
    let needed = Kind::ALL.iter().map(|kind| kind.layout_id(None)).chain([content.id.clone()]);
    needed.into_iter().all(|id| made.layouts.iter().find(|layout| layout.id == id).zip(own(&id)).is_some_and(|(made, own)| complete(own, made))).then(|| (geometry(style, Version::Second), content))
}

/// Whether a layout has a place for every text that composing puts into this template.
fn complete(own: &SlideLayout, made: &SlideLayout) -> bool {
    let holds = |element: &Element, template: &Element| match (element, template) {
        (Element::Text { width, height, font_size, format, .. }, Element::Text { format: offered, .. }) => format.placeholder == offered.placeholder
            && (offered.placeholder.as_ref().is_some_and(|placeholder| placeholder.index == crate::preset_stages::NUMERAL) || *width >= 8.0 * font_size && *height >= crate::rich_text::open_line(*font_size)),
        _ => false,
    };
    let filled = |template: &Element| matches!(template, Element::Text { format, .. } if format.placeholder.is_some()) && crate::fields::special(template).is_none();
    made.elements.iter().filter(|template| filled(template)).all(|template| own.elements.iter().any(|element| holds(element, template)))
}

/// Whether this is a layout for a cover, a section, a statement or a closing slide from a version whose designs had a drawing on each. The deck keeps
/// it, with the place that it has for each text, until a design is applied again.
fn is_drawn(own: &SlideLayout, made: &SlideLayout) -> bool {
    Kind::of(&own.id).is_some_and(|(_, place)| place.is_none())
        && own.elements.iter().any(|element| is_drawing(&own.id, element) && made.elements.iter().all(|template| template.bounds().0 != element.bounds().0)) && complete(own, made)
}

fn is_drawing(layout: &str, element: &Element) -> bool { !matches!(element, Element::Text { .. }) && element.bounds().0.strip_prefix(layout).is_some_and(|name| name.starts_with('-')) }

/// Whether a design has such a layout, where `made` has another one today.
fn has_drawings(design: &Design, made: &Design) -> bool {
    made.layouts.iter().any(|made| design.layouts.iter().any(|own| own.id == made.id && own.master_id == "preset-master" && is_drawn(own, made)))
}

/// How many templates of a preset a design has where they are made for this page.
fn in_place(design: &Design, made: &Design, page: (u32, u32)) -> usize {
    let mut made = std::borrow::Cow::Borrowed(made);
    if page != USUAL { crate::canvas::fit_templates(made.to_mut(), page); }
    let frame = |element: &Element| { let (_, x, y, width, height) = element.bounds(); [x, y, width, height] };
    let count = |own: &[Element], templates: &[Element]| templates.iter().filter(|template| own.iter().any(|element| {
        element.bounds().0 == template.bounds().0 && frame(element).iter().zip(frame(template)).all(|(own, made)| (own - made).abs() <= 0.01)
    })).count();
    design.masters.iter().filter(|master| master.id == "preset-master").map(|master| count(&master.elements, &made.masters[0].elements)).sum::<usize>()
        + made.layouts.iter().filter_map(|template| Some(count(&design.layouts.iter().find(|layout| layout.id == template.id)?.elements, &template.elements))).sum::<usize>()
}

/// A deck without slides on the usual page, for which slides are composed in our designs, and whether they come to its own page from there by scaling:
/// `resize_canvas` with `keep` leaves templates and slides as they are where they fit. `None` for a deck of the usual page, and for one with another design.
pub(crate) fn composing_page(deck: &Deck) -> Result<Option<(Deck, bool)>> {
    let page = (deck.width, deck.height);
    let Some((own, style)) = deck.design.as_ref().filter(|_| page != USUAL).and_then(|design| Some((design, style_of(design)?))) else { return Ok(None); };
    let made = build(style, Version::Second)?.design;
    if page.0 >= USUAL.0 && page.1 >= USUAL.1 && in_place(own, &made, USUAL) >= in_place(own, &made, page) {
        return Ok(Some((Deck { width: USUAL.0, height: USUAL.1, ..deck.clone() }, false)));
    }
    let mut usual = crate::canvas::to_usual(deck);
    if let Some(design) = &mut usual.design { settle_resized(design, own, page, USUAL)?; }
    Ok(Some((usual, true)))
}

fn style(id: &str) -> Result<&'static Style> {
    STYLES.iter().find(|style| style.id == id).ok_or_else(|| Error::Invalid(if id == crate::setup::PLAIN {
        format!("design preset {id} is the empty page of create_presentation, and nothing else can have it: name a preset of get_design, or leave design_preset out of a new report, which then has {}", crate::setup::DEFAULT)
    } else { format!("design preset {id} not found; get_design lists the preset IDs") }))
}

/// Sizes of the slides that open, divide and close a deck. The caption is the date line of a cover; footers use the caption size of the tokens.
pub(crate) fn voice(id: &str, margin: f64, heading: f64, body: f64) -> Voice {
    Voice { margin, display: if id == "dynamic" { 72.0 } else { heading + 14.0 }, lead: body + 2.0, label: 22.0, caption: 18.0 }
}

/// Frame of the footer on a content slide. It shares a line with the slide number: below the rule of the master, or behind its marks.
pub(crate) fn footer(id: &str, margin: f64) -> [f64; 4] {
    let (indent, top) = match id { "minimal" => (64.0, 670.0), "pop" => (128.0, 672.0), _ => (0.0, 684.0) };
    [margin + indent, top, 1280.0 - margin * 2.0 - indent - 80.0, 24.0]
}

/// Version 2 of the templates from the content layouts of version 1. The ornaments of the master belong to content slides; the slides that open
/// and divide a deck leave them out.
fn second(style: &Style, master: &mut Master, first: Vec<SlideLayout>) -> Vec<SlideLayout> {
    let (margin, caption, foot) = (style.margin, (style.body - 8.0).max(16.0), footer(style.id, style.margin));
    let number = |width: f64| [1280.0 - margin - width, foot[1], width, foot[3]];
    let furniture = |owner: &str| crate::preset_stages::furniture(owner, foot, "@dk2", number(64.0), "@dk2", caption);
    master.elements.extend(furniture("preset-master"));
    let mut content: BTreeMap<String, SlideLayout> = first.into_iter().map(|layout| (layout.id.clone(), layout)).collect();
    let mut stages: BTreeMap<Kind, Vec<SlideLayout>> = BTreeMap::new();
    let (manner, voice) = (manner(style.id), voice(style.id, margin, style.heading, style.body));
    for (kind, place) in Kind::ALL.into_iter().flat_map(|kind| kind.places().iter().map(move |place| (kind, *place))) {
        let stage = crate::preset_stages::stage(&manner, &voice, kind, place);
        let id = kind.layout_id(place);
        let name = match kind { Kind::Cover => "Cover", Kind::Section => "Section header", Kind::Statement => "Statement", Kind::Closing => "Closing and next steps" };
        let suffix = match place { None => "", Some(PicturePlace::Half) => ", picture beside", Some(PicturePlace::Full) if kind == Kind::Closing => ", picture behind", Some(PicturePlace::Full) => ", picture over the page", Some(PicturePlace::Band) => ", picture above" };
        // The place of a picture is the first of the places, so that a picture in it lies under the words.
        let color = if kind == Kind::Closing { "@lt1" } else { stage.muted };
        let mut elements: Vec<Element> = stage.band.into_iter().chain(stage.picture.map(|frame| picture_place(frame, color))).chain(stage.texts).collect();
        match kind {
            Kind::Cover | Kind::Section => {}
            Kind::Statement => {
                // The footer and the number of a statement end with its words, clear of a picture. On one the number goes first, so that the words
                // reach no farther than their longest line.
                let ([left, width], [_, y, _, height], [first, gap]) = (stage.column, foot, NUMBER_FIRST);
                let (footer, number) = if place == Some(PicturePlace::Full) { ([left + first + gap, width - first - gap], [left, first]) } else { ([left, width - 80.0], [left + width - 64.0, 64.0]) };
                let row = |[x, width]: [f64; 2]| [x, y, width, height];
                elements.extend(crate::preset_stages::furniture(&id, row(footer), stage.muted, row(number), stage.muted, caption));
            }
            Kind::Closing => elements.extend(furniture(&id)),
        }
        stages.entry(kind).or_default().push(SlideLayout { id, hide_master_graphics: stage.hides_master.then_some(true), ..layout("", &format!("{name}{suffix}"), stage.background.as_deref(), elements) });
    }
    let title = content.get("preset-title-content").map(|layout| layout.elements[..1].to_vec()).unwrap_or_default();
    ["blank", "cover", "title-only", "title-content", "two-columns", "section", "statement", "three-cards", "visual-content", "closing"].into_iter().flat_map(|id| {
        if let Some(stages) = Kind::of(&format!("preset-{id}")).and_then(|(kind, _)| stages.remove(&kind)) { return stages; }
        let kept = if id == "title-only" { Some(layout(id, "Title only", None, title.clone())) } else { content.remove(&format!("preset-{id}")) };
        kept.into_iter().map(|mut kept| { let own = furniture(&kept.id); kept.elements.extend(own); kept }).collect()
    }).collect()
}

fn build(style: &Style, version: Version) -> Result<Preset> {
    let margin = style.margin;
    let width = 1280.0 - margin * 2.0;
    let column = (width - style.gutter) / 2.0;
    let shared = geometry(style, version);
    let body_top = shared.body_top;
    let body_height = 640.0 - body_top;
    let title = || text("title", [margin, 64.0, width, 112.0], style.heading, "Key message", PlaceholderKind::Title, 0);
    let mut master = Master { id: "preset-master".into(), name: style.name.into(), background: "@lt1".into(), elements: Vec::new(), theme: None };
    match style.id {
        "minimal" => master.elements.push(rectangle("preset-footer-rule", [margin, 681.0, 48.0, 2.0], "@accent1")),
        "stylish" => {
            master.elements.push(rectangle("preset-side-rule", [32.0, 64.0, 6.0, 112.0], "@accent1"));
            master.elements.push(rectangle("preset-footer-rule", [margin, 680.0, width, 2.0], "@dk1"));
        }
        "pop" => {
            for (index, color) in ["@accent1", "@accent2", "@accent3"].iter().enumerate() {
                master.elements.push(rectangle(&format!("preset-color-{index}"), [margin + index as f64 * 40.0, 681.0, 32.0, 6.0], color));
            }
        }
        "dynamic" => master.elements.push(Element::Polygon { visual: None, id: "preset-corner".into(), x: 1152.0, y: 0.0, width: 128.0, height: 64.0, points: vec![[0.0,0.0],[1.0,0.0],[1.0,1.0]], fill: "@accent1".into(), stroke: "@dk1".into(), stroke_width: 0.0 }),
        "luxury" => {
            master.elements.push(rectangle("preset-footer-rule", [margin, 676.0, width, 1.0], "@accent1"));
            // A long footer runs through the middle of the page, where version 1 has a small accent.
            if version == Version::First { master.elements.push(rectangle("preset-footer-accent", [628.0, 688.0, 24.0, 2.0], "@accent1")); }
        }
        _ => {
            master.elements.push(rectangle("preset-top-rule", [margin, 40.0, if style.id == "public" { 72.0 } else { width }, 4.0], "@accent1"));
            master.elements.push(rectangle("preset-footer-rule", [margin, 680.0, width, 2.0], "@lt2"));
        }
    }
    let cover_width = if style.id == "dynamic" { width * 0.75 } else { width };
    let mut cover = text("title", [margin, 180.0, cover_width, 168.0], style.heading + 16.0, "Presentation title", PlaceholderKind::Title, 0);
    let mut subtitle = text("subtitle", [margin, 384.0, width, 120.0], style.body, "Subtitle", PlaceholderKind::Subtitle, 1);
    if style.id == "luxury" {
        for element in [&mut cover, &mut subtitle] { if let Element::Text { format, .. } = element { format.alignment = TextAlign::Center; } }
    }
    let mut cover_graphics = Vec::new();
    let cover_background = match style.id {
        "stylish" => {
            if let Element::Text { width, color, .. } = &mut cover { *width = 760.0; *color = "@lt1".into(); }
            if let Element::Text { width, color, .. } = &mut subtitle { *width = 760.0; *color = "@lt1".into(); }
            cover_graphics.push(rectangle("preset-cover-panel", [940.0, 128.0, 268.0, 440.0], "@accent1"));
            Some("@dk1")
        }
        "dynamic" => {
            if let Element::Text { color, font_size, .. } = &mut cover { *color = "@lt1".into(); *font_size = 84.0; }
            if let Element::Text { color, .. } = &mut subtitle { *color = "@lt1".into(); }
            cover_graphics.push(rectangle("preset-cover-block", [960.0, 568.0, 272.0, 72.0], "@dk1"));
            Some("@accent1")
        }
        "pop" => {
            if let Element::Text { x, width, .. } = &mut cover { *x += 32.0; *width -= 32.0; }
            if let Element::Text { x, width, .. } = &mut subtitle { *x += 32.0; *width -= 32.0; }
            cover_graphics.push(rectangle("preset-cover-line", [margin, 180.0, 12.0, 312.0], "@accent1"));
            for (index, color) in ["@accent1", "@accent2", "@accent3"].iter().enumerate() {
                cover_graphics.push(rectangle(&format!("preset-cover-tile-{index}"), [margin + index as f64 * 112.0, 552.0, 96.0, 64.0], color));
            }
            Some("@lt2")
        }
        "trust" => {
            if let Element::Text { color, .. } = &mut cover { *color = "@accent1".into(); }
            cover_graphics.push(rectangle("preset-cover-rule", [margin, 356.0, width, 4.0], "@accent1"));
            None
        }
        "luxury" => {
            cover_graphics.push(rectangle("preset-cover-rule", [512.0, 144.0, 256.0, 1.0], "@accent1"));
            None
        }
        _ => None,
    };
    cover_graphics.extend([cover, subtitle]);
    let mut section = text("title", [margin, 244.0, width, 220.0], style.heading + 12.0, "Section title", PlaceholderKind::Title, 0);
    if let Element::Text { color, .. } = &mut section { *color = "@lt1".into(); }
    let colors = Theme { name: style.name.into(), colors: COLOR_KEYS.into_iter().zip(style.colors).map(|(key, value)| (key.into(), value.into())).collect(), fonts: ThemeFonts::new(style.major, style.minor, style.east_asian, style.minor) };
    let card_width = (width - 2.0 * style.gutter) / 3.0;
    let mut cards = vec![title()];
    for index in 0..3 {
        let horizontal = margin + index as f64 * (card_width + style.gutter);
        let panel = [horizontal, body_top, card_width, body_height];
        let words = match (version, surface(style.id)) {
            (Version::First, _) => {
                cards.push(rectangle(&format!("preset-panel-{index}"), panel, "@lt2"));
                cards.push(rectangle(&format!("preset-panel-rule-{index}"), [horizontal, body_top, card_width, if style.id == "pop" { 8.0 } else { 3.0 }], ["@accent1", "@accent2", "@accent3"][index]));
                [horizontal + 20.0, body_top + 32.0, card_width - 40.0, body_height - 56.0]
            }
            (Version::Second, (Surface::Open, _)) => {
                if index > 0 { cards.push(crate::composition_blocks::hairline(format!("preset-divider-{index}"), [(horizontal - style.gutter / 2.0).round(), body_top, 1.0, body_height], "@dk2", 0.4)); }
                panel
            }
            (Version::Second, (look, radius)) => {
                let border = (look == Surface::Outline).then(|| crate::parts::border(&colors));
                cards.push(crate::composition_blocks::area(format!("preset-panel-{index}"), panel, (if border.is_some() { "@lt1" } else { "@lt2" }, None), radius, border.as_deref(), style.body));
                [horizontal + 24.0, body_top + 24.0, card_width - 48.0, body_height - 48.0]
            }
        };
        cards.push(text(&format!("body-{index}"), words, style.body, ["First point", "Second point", "Third point"][index], PlaceholderKind::Body, index as u32 + 1));
    }
    let visual_x = margin + column + style.gutter;
    let mut layouts = vec![
        layout("blank", "Blank", None, Vec::new()),
        layout("cover", "Cover", cover_background, cover_graphics),
        layout("title-content", "Title and content", None, vec![title(), text("body", [margin, body_top, width, body_height], style.body, "Supporting content", PlaceholderKind::Body, 1)]),
        layout("two-columns", "Two columns", None, vec![title(), text("body-left", [margin, body_top, column, body_height], style.body, "Left content", PlaceholderKind::Body, 1), text("body-right", [visual_x, body_top, column, body_height], style.body, "Right content", PlaceholderKind::Body, 2)]),
        layout("section", "Section header", Some("@accent1"), vec![section]),
        layout("three-cards", "Three points", None, cards),
        layout("visual-content", "Text and visual", None, vec![title(), text("body", [margin, body_top, column, body_height], style.body, "Key insight", PlaceholderKind::Body, 1), rectangle("preset-visual-region", [visual_x, body_top, column, body_height], "@lt2")]),
    ];
    if version == Version::Second { layouts = second(style, &mut master, layouts); }
    let design = Design { theme: colors, masters: vec![master], layouts };
    crate::design::validate_design(&design)?;
    let mut regions = Vec::new();
    for target in ["blank", "title-content", "two-columns", "three-cards", "visual-content", "title-only"] {
        if target == "title-only" && version == Version::First { continue; }
        let count = if target == "two-columns" { 2 } else if target == "three-cards" { 3 } else { 1 };
        for index in 0..count {
            let region_width = if target == "visual-content" { column } else { (width - (count - 1) as f64 * style.gutter) / count as f64 };
            let horizontal = if target == "visual-content" { visual_x } else { margin + index as f64 * (region_width + style.gutter) };
            regions.push(Region { layout_id: format!("preset-{target}"), name: if target == "visual-content" { "Visual / chart / part".into() } else { format!("Content {}", index + 1) }, x: horizontal, y: body_top, width: region_width, height: body_height });
        }
    }
    Ok(Preset { id: style.id.into(), name: style.name.into(), default: style.id == crate::setup::DEFAULT, rules: Rules { margin, gutter: style.gutter, heading_size: style.heading, body_size: style.body, regions }, design })
}

pub fn catalog() -> Result<Vec<Preset>> { STYLES.iter().map(|style| build(style, Version::Second)).collect() }

/// The fonts of the designs, each typeface of running text once.
pub(crate) fn typefaces() -> Vec<ThemeFonts> {
    let mut found: Vec<ThemeFonts> = Vec::new();
    for style in &STYLES { if !found.iter().any(|known| known.minor == style.minor && known.east_asian == style.east_asian) { found.push(ThemeFonts::new(style.major, style.minor, style.east_asian, style.minor)); } }
    found
}

fn same_value(actual: &serde_json::Value, expected: &serde_json::Value, tolerance: f64) -> bool {
    match (actual, expected) {
        (serde_json::Value::Number(left), serde_json::Value::Number(right)) => left.as_f64().zip(right.as_f64()).is_some_and(|(left, right)| (left - right).abs() < tolerance),
        (serde_json::Value::Array(left), serde_json::Value::Array(right)) => left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same_value(left, right, tolerance)),
        (serde_json::Value::Object(left), serde_json::Value::Object(right)) => left.len() == right.len() && right.iter().all(|(key, value)| left.get(key).is_some_and(|actual| same_value(actual, value, tolerance))),
        _ => actual == expected,
    }
}

/// A template without what its user may set, which is the text of a footer or a slide number and the index the placeholder got beside others,
/// and without what nobody sees: the text settings of a shape that holds no text, which come back from a file spelled out, and the color of an
/// outline without a width, which a file does not say.
fn furnished(element: &Element) -> std::borrow::Cow<'_, Element> {
    let blank = matches!(element, Element::Shape { text, .. } if text.is_empty());
    if !blank && crate::fields::special(element).is_none() && !crate::preset_stages::is_picture_place(element) { return std::borrow::Cow::Borrowed(element); }
    let mut element = element.clone();
    match &mut element {
        Element::Shape { format, stroke, stroke_width, .. } => {
            *format = TextFormat::default();
            if *stroke_width <= 0.0 { *stroke = "none".into(); }
        }
        Element::Text { text, format, .. } => {
            text.clear(); format.paragraphs.clear();
            if let Some(placeholder) = &mut format.placeholder { placeholder.index = 0; }
        }
        _ => {}
    }
    std::borrow::Cow::Owned(element)
}

/// Whether a layout is one of version 2, by what only that version has.
pub(crate) fn is_second(layout: &SlideLayout) -> bool {
    layout.master_id == "preset-master" && (layout.hides_master() || layout.elements.iter().any(|element| element.bounds().0 == PRESET_NUMBER))
}

/// Whether a file that is saved takes `new` whole in the place of `old`: the template of one preset after that of another, as an object of
/// another kind or a field with another look, which can also be one that was added to the preset. Everything else is patched, and neither of
/// these two can be.
pub(crate) fn exchanged(part: &str, old: &Element, new: &Element) -> bool {
    if !part.starts_with("preset-") || !old.bounds().0.starts_with("preset-") && crate::fields::special(old).is_none() { return false; }
    match (old, new) {
        (Element::Text { font_size, color, bold, format, .. }, Element::Text { font_size: next_size, color: next_color, bold: next_bold, format: next, .. }) =>
            crate::fields::has_fields(old) && !(font_size == next_size && color == next_color && bold == next_bold && crate::fields::same_inherited_format(format, next)),
        _ => std::mem::discriminant(old) != std::mem::discriminant(new),
    }
}

/// How far a number of a template may be from what it was made with. A file says the size of a text in hundredths of a point, which the sizes
/// on the usual page are and those on another page are not.
fn tolerance(page: (u32, u32)) -> f64 { if page == USUAL { 0.0001 } else { 0.01 } }

fn contains_templates(actual: &[Element], templates: &[Element], tolerance: f64) -> Result<bool> {
    for template in templates {
        let Some(element) = actual.iter().find(|entry| entry.bounds().0 == template.bounds().0) else { return Ok(false); };
        if !same_value(&serde_json::to_value(furnished(element))?, &serde_json::to_value(furnished(template))?, tolerance) { return Ok(false); }
    }
    Ok(true)
}

/// Gives large words in the accent color the ink of the theme where the deck has it for them, because its accent is too pale for words (`settle_ink`).
fn darken(layouts: &mut [SlideLayout], design: &Design) {
    for layout in layouts {
        let Some(own) = design.layouts.iter().find(|own| own.id == layout.id) else { continue; };
        for element in &mut layout.elements {
            let Element::Text { id, color, .. } = element else { continue; };
            if color == "@accent1" && own.elements.iter().any(|entry| matches!(entry, Element::Text { id: other, color: shown, .. } if other == id && shown == "@dk1")) { *color = "@dk1".into(); }
        }
    }
}

/// Gives the words on the accent color of these templates another ink.
fn dye(layouts: &mut [SlideLayout], ink: &str) {
    for layout in layouts { for index in on_accent(layout) { if let Element::Text { color, .. } = &mut layout.elements[index] { *color = ink.into(); } } }
}

/// Words on the accent color are white, or dark where the theme has a light accent: see `preset_stages::ink`. When the colors of a theme change,
/// words with the ink of the previous ones get that of the new ones: in the templates of a preset, on the slides that follow them, on the
/// slides that were composed, with a preset or without, and on shapes in the accent color, such as the heads of cards. Another color was chosen
/// by somebody and stays. Large words that have the accent color themselves take the ink of the theme where they could not be read, and get it back with the next
/// theme that allows it. Call it with the new design in the deck, while its slides still say their colors as before.
pub(crate) fn settle_ink(deck: &mut Deck, previous: &Design) -> Result<()> {
    let Some(mut design) = deck.design.take() else { return Ok(()); };
    let colors = |theme: &Theme| ["lt1", "dk1", "accent1"].map(|slot| theme.colors.get(slot).cloned());
    let mut inks: BTreeMap<String, (&str, &str)> = design.masters.iter().filter_map(|master| {
        let (before, now) = (crate::design::master_theme(previous, &master.id), crate::design::master_theme(&design, &master.id));
        (colors(before) != colors(now)).then(|| (master.id.clone(), (ink(before), ink(now))))
    }).collect();
    // White is what the templates say, also in a deck from the time before the ink was chosen by its contrast.
    if let Some((had, now)) = inks.get_mut("preset-master") {
        for layout in design.layouts.iter_mut().filter(|layout| layout.master_id == "preset-master" && layout.id.starts_with("preset-")) {
            let before = previous.layouts.iter().find(|entry| entry.id == layout.id);
            for index in on_accent(layout) {
                let Element::Text { id, color, .. } = &mut layout.elements[index] else { continue; };
                let kept = before.is_none_or(|before| before.elements.iter().any(|entry| matches!(entry, Element::Text { id: other, color: shown, .. } if other == id && shown == color)));
                if kept && (color == "@lt1" || color.as_str() == *had) { *had = if color == "@lt1" { "@lt1" } else { "@dk1" }; *color = (*now).into(); }
            }
        }
    }
    // The placeholders whose words went from the accent color to the ink or back, with both.
    let mut turned: BTreeMap<(String, u32), [&str; 2]> = BTreeMap::new();
    if let Some(made) = Some(&design).filter(|_| inks.contains_key("preset-master")).and_then(unchanged) {
        let themes = [previous, &design].map(|design| crate::design::master_theme(design, "preset-master").clone());
        for template in &made.layouts {
            let Some(layout) = design.layouts.iter_mut().find(|layout| layout.id == template.id && layout.master_id == "preset-master") else { continue; };
            if is_drawn(layout, template) { continue; }
            let ground = layout.background.clone().unwrap_or_else(|| "@lt1".into());
            let [was, now] = [&themes[0], &themes[1]].map(|theme| pale(theme, &ground));
            for made in &template.elements {
                let Element::Text { id, color, format, .. } = made else { continue; };
                if color != "@accent1" { continue; }
                let Some(Element::Text { color, .. }) = layout.elements.iter_mut().find(|element| matches!(element, Element::Text { id: other, .. } if other == id)) else { continue; };
                let next = match color.as_str() { "@accent1" if now => ["@accent1", "@dk1"], "@dk1" if was && !now => ["@dk1", "@accent1"], _ => continue };
                *color = next[1].into();
                if let Some(placeholder) = &format.placeholder { turned.insert((template.id.clone(), placeholder.index), next); }
            }
        }
    }
    for page in 0..deck.slides.len() {
        let slide = &mut deck.slides[page];
        let Some((layout, (had, now))) = design.layout_or_first(slide.layout_id.as_deref()).and_then(|layout| Some((layout, inks.get(&layout.master_id)?))) else { continue; };
        for element in &mut slide.elements {
            crate::design::follow(element, layout);
            let Element::Text { color, format, .. } = element else { continue; };
            let Some([was, next]) = format.placeholder.as_ref().filter(|_| !format.inherit_layout).and_then(|placeholder| turned.get(&(layout.id.clone(), placeholder.index))) else { continue; };
            if color.as_str() != *was { continue; }
            for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter(|run| run.style.color.as_deref() == Some(*was)) { run.style.color = Some((*next).into()); }
            *color = (*next).into();
        }
        if had != now {
            for element in &mut slide.elements {
                let Element::Shape { fill, text, color, format, visual, .. } = element else { continue; };
                if fill != "@accent1" || color.as_str() != *had || text.trim().is_empty() || visual.as_ref().is_some_and(|visual| visual.opacity.is_some() || visual.gradient.is_some()) { continue; }
                for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter(|run| run.style.color.as_deref() == Some(*had)) { run.style.color = Some((*now).into()); }
                *color = (*now).into();
            }
        }
        let names = crate::composition_stage::composed(&slide.elements);
        let offered = |format: &TextFormat| format.placeholder.is_some() && layout.elements.iter().any(|template| matches!(template, Element::Text { format: other, .. } if other.placeholder == format.placeholder));
        let ours = |element: &Element| matches!(element, Element::Text { id, color, format, .. } if color.as_str() == *had && !format.inherit_layout && (names.contains_key(id) || offered(format)));
        let found: BTreeSet<String> = slide.elements.iter().filter(|element| had != now && ours(element)).map(|element| element.bounds().0.to_owned()).collect();
        if found.is_empty() { continue; }
        deck.design = Some(design);
        let backdrops = crate::contrast::text_backdrops(deck, page);
        design = deck.design.take().unwrap_or_default();
        for element in &mut deck.slides[page].elements {
            let Element::Text { id, color, format, .. } = element else { continue; };
            if !found.contains(id) || !backdrops.get(id).is_some_and(|found| found.backdrop == crate::contrast::Backdrop::Solid("@accent1".into())) { continue; }
            // A text of an opened file says its color in its runs as well.
            for run in format.paragraphs.iter_mut().flat_map(|paragraph| &mut paragraph.runs).filter(|run| run.style.color.as_deref() == Some(color.as_str())) { run.style.color = Some((*now).into()); }
            *color = (*now).into();
        }
    }
    deck.design = Some(design);
    Ok(())
}

fn identify(design: &Design) -> Result<Option<(Preset, Version)>> { identify_on(design, USUAL) }

/// The preset whose templates a design has on a page of this size. The answer has them as they are made, for the usual page. The layouts of the slides that
/// open, divide and close a deck can be those of an earlier version (`is_drawn`), which tells nothing about the others: they are the same in both.
fn identify_on(design: &Design, page: (u32, u32)) -> Result<Option<(Preset, Version)>> {
    let Some(master) = design.masters.iter().find(|master| master.id == "preset-master") else { return Ok(None); };
    // With a light accent the words on it are dark in all templates alike.
    let dark = design.layouts.iter().any(|layout| layout.id == Kind::Section.layout_id(None) && layout.elements.iter().any(|element| matches!(element, Element::Text { id, color, .. } if id == "title" && color == "@dk1")));
    // A layout of version 1 can have been added to a deck of version 2 as the user's own, but not the other way round.
    let mut versions: Vec<(&Style, Version)> = [Version::Second, Version::First].into_iter().flat_map(|version| STYLES.iter().map(move |style| (style, version))).collect();
    // The master names its preset as a rule, and each of the others would have to be made to be compared.
    versions.sort_by_key(|(style, _)| style.name != master.name);
    for (style, version) in versions {
        let mut preset = build(style, version)?;
        if dark { dye(&mut preset.design.layouts, "@dk1"); }
        darken(&mut preset.design.layouts, design);
        let mut shown = std::borrow::Cow::Borrowed(&preset.design);
        if page != USUAL { crate::canvas::fit_templates(shown.to_mut(), page); }
        if master.background != shown.masters[0].background || !contains_templates(&master.elements, &shown.masters[0].elements, tolerance(page))? { continue; }
        let mut matching = true;
        for template in &shown.layouts {
            let stage = Kind::of(&template.id).filter(|_| version == Version::Second);
            let Some(layout) = design.layouts.iter().find(|layout| layout.id == template.id && layout.master_id == master.id) else {
                // A deck can be from before the layouts with a picture.
                if stage.is_some_and(|(_, place)| place.is_some()) { continue; }
                matching = false; break;
            };
            if stage.is_some() && is_drawn(layout, template) { continue; }
            if layout.background != template.background || layout.hides_master() != template.hides_master() || !contains_templates(&layout.elements, &template.elements, tolerance(page))? { matching = false; break; }
        }
        if matching { return Ok(Some((preset, version))); }
    }
    Err(Error::Conflict("preset master is foreign or its templates were edited; retain or duplicate it before replacing the preset".into()))
}

/// The master of the design that every new deck starts with.
const STARTER: &str = "master-1";

/// Whether the master and layouts that every new deck starts with are still as AISlide made them. A preset brings its own; with both in the
/// file, PowerPoint's layout menu shows "Blank" and "Two columns" twice.
fn is_starter(design: &Design, page: (u32, u32)) -> Result<bool> {
    let made = Design::starter(page);
    let same = |actual: &[Element], template: &[Element]| -> Result<bool> { Ok(same_value(&serde_json::to_value(actual)?, &serde_json::to_value(template)?, tolerance(page))) };
    let Some(master) = design.masters.iter().find(|master| master.id == STARTER) else { return Ok(false); };
    if master.theme.is_some() || master.name != made.masters[0].name || master.background != made.masters[0].background || !same(&master.elements, &made.masters[0].elements)? { return Ok(false); }
    for layout in design.layouts.iter().filter(|layout| layout.master_id == master.id) {
        let Some(template) = made.layouts.iter().find(|template| template.id == layout.id) else { return Ok(false); };
        if layout.name != template.name || layout.background != template.background || layout.hides_master() || !same(&layout.elements, &template.elements)? { return Ok(false); }
    }
    Ok(true)
}

/// Whether this is the design that every new deck starts with, at any size and with any theme, and not somebody's template: one white master
/// and the four starter layouts with their placeholders. What a user added to it does not matter here. The file of a deck without a design has only the first of these layouts, the
/// empty one.
pub(crate) fn is_plain(design: &Design) -> bool {
    let made = Design::default();
    let holds = |layout: &SlideLayout, template: &Element| layout.elements.iter().any(|element| matches!((element, template), (Element::Text { id, format, .. }, Element::Text { id: other, format: expected, .. }) if id == other && format.placeholder == expected.placeholder));
    matches!(design.masters.as_slice(), [master] if master.id == STARTER && master.background == made.masters[0].background)
        && (matches!(design.layouts.as_slice(), [only] if only.is_blank() && only.background == made.layouts[0].background)
            || made.layouts.iter().all(|template| design.layouts.iter().any(|layout| layout.id == template.id && layout.background == template.background && template.elements.iter().all(|element| holds(layout, element)))))
}

/// Puts what the user added to a master or layout next to the new templates, and carries over the words of the footer and whether the slide
/// numbers are on. `taken` collects the placeholder indices of the additions.
/// `owner` is the ID of that master or layout: a drawing that an earlier version of the preset had on it is no addition.
fn retain_additions(owner: &str, target: &mut Vec<Element>, existing: &[Element], previous: &[Element], taken: &mut BTreeSet<u32>) -> Result<()> {
    for element in existing.iter().filter(|element| !is_drawing(owner, element) && !previous.iter().any(|template| template.bounds().0 == element.bounds().0)) {
        if target.iter().any(|template| template.bounds().0 == element.bounds().0) { return Err(Error::Conflict("custom element ID conflicts with the selected preset".into())); }
        if let Element::Text { format, .. } = element { taken.extend(format.placeholder.as_ref().map(|placeholder| placeholder.index)); }
        target.push(element.clone());
    }
    for name in [PRESET_FOOTER, PRESET_NUMBER] {
        let Some(mut shown) = existing.iter().find(|element| element.bounds().0 == name).cloned() else { continue; };
        crate::fields::drop_repeated(&mut shown);
        if let (Element::Text { text: words, format: had, .. }, Some(Element::Text { text, format, .. })) = (shown, target.iter_mut().find(|element| element.bounds().0 == name)) {
            *text = words; format.paragraphs = had.paragraphs;
        }
    }
    Ok(())
}

/// The footer and the slide number make room when a placeholder that the user added has their index: the same new one on the master and on
/// every layout, because a field is found by it.
fn make_room(design: &mut Design, mut taken: BTreeSet<u32>) {
    for id in [PRESET_FOOTER, PRESET_NUMBER] {
        let mut offered: Vec<&mut Placeholder> = design.masters.iter_mut().map(|master| &mut master.elements).chain(design.layouts.iter_mut().map(|layout| &mut layout.elements)).flatten().filter_map(|element| match element {
            Element::Text { id: own, format, .. } if own == id => format.placeholder.as_mut(),
            _ => None,
        }).collect();
        if !offered.iter().any(|placeholder| taken.contains(&placeholder.index)) { continue; }
        let Some(free) = (20..).find(|index| !taken.contains(index)) else { continue; };
        taken.insert(free);
        for placeholder in &mut offered { placeholder.index = free; }
    }
}

pub fn apply(deck: Deck, preset_id: &str) -> Result<Deck> { Ok(apply_with_warnings(deck, preset_id)?.0) }

/// Applies a preset and tells which texts it has too little room for: those that got smaller, and those that do not fit.
pub fn apply_with_warnings(mut deck: Deck, preset_id: &str) -> Result<(Deck, Vec<crate::export_static::RenderWarning>)> {
    crate::model::validate_deck(&deck)?;
    let (page, fields) = ((deck.width, deck.height), crate::fields::added(&deck));
    // The date, the footer and the number of a slide make room for its content on the page that the deck has, before and after.
    let mut moved = crate::fields::step_back(&mut deck)?;
    // `resize_canvas` with `keep` can leave the templates of a preset as they were on a larger page. The slides fit them, and those of another
    // preset take their place there.
    let (mut deck, warnings) = if page == USUAL || deck.design.as_ref().is_some_and(|design| matches!(identify(design), Ok(Some(_)))) {
        dress(deck, preset_id, 1.0, &fields, &mut moved.templates)?
    } else { dress_there(&deck, preset_id, &fields, &mut moved.templates)? };
    crate::fields::step_aside_from(&mut deck, &moved);
    crate::model::validate_deck(&deck)?;
    Ok((deck, warnings))
}

/// Applies a preset to a deck on a page of another size. A preset is made for the usual page: the deck comes to that page and back, and what the preset leaves alone
/// stays as it is.
fn dress_there(deck: &Deck, preset_id: &str, fields: &BTreeSet<(Option<String>, String)>, moved: &mut BTreeSet<(String, u32)>) -> Result<(Deck, Vec<crate::export_static::RenderWarning>)> {
    let page = (deck.width, deck.height);
    let mut usual = crate::canvas::to_usual(deck);
    if let (Some(design), Some(own)) = (&mut usual.design, &deck.design) {
        // `resize_canvas` with `keep` leaves the templates of a new deck as they were on a larger page too.
        if is_starter(own, USUAL)? { settle_starter(design, USUAL); }
        settle_templates(design, own, page, USUAL)?;
    }
    crate::design::follow_layouts(&mut usual);
    let (across, down) = crate::canvas::from_usual(page);
    let (mut dressed, warnings) = dress(usual.clone(), preset_id, across.min(down), fields, moved)?;
    crate::canvas::return_to(&mut dressed, &usual, deck)?;
    Ok((dressed, warnings))
}

/// Gives the master and the layouts of a new deck what they are made of on this page.
fn settle_starter(design: &mut Design, page: (u32, u32)) {
    let made = Design::starter(page);
    design.masters.iter_mut().filter(|master| master.id == STARTER).for_each(|master| master.elements.clone_from(&made.masters[0].elements));
    for layout in design.layouts.iter_mut().filter(|layout| layout.master_id == STARTER) {
        if let Some(template) = made.layouts.iter().find(|template| template.id == layout.id) { layout.elements.clone_from(&template.elements); }
    }
}

/// `settle_templates` for a deck whose page gets another size. Templates that somebody has edited, and those of others, are only scaled.
pub(crate) fn settle_resized(design: &mut Design, own: &Design, from: (u32, u32), to: (u32, u32)) -> Result<()> {
    match settle_templates(design, own, from, to) { Err(Error::Conflict(_)) => Ok(()), settled => settled }
}

/// Templates that came to another page with their deck, as they are made for it: a size that stopped at the end of its range on the page before,
/// or was rounded in a file, comes back as another one. `own` has them as they were there.
fn settle_templates(design: &mut Design, own: &Design, from: (u32, u32), to: (u32, u32)) -> Result<()> {
    if is_starter(own, from)? { settle_starter(design, to); }
    let Some((mut preset, _)) = identify_on(own, from)? else { return Ok(()); };
    crate::canvas::fit_templates(&mut preset.design, to);
    let settle = |elements: &mut [Element], templates: &[Element]| {
        for template in templates {
            let Some(element) = elements.iter_mut().find(|element| element.bounds().0 == template.bounds().0) else { continue; };
            let mut made = template.clone();
            // The words of a footer and the index of its placeholder are those of the user (`furnished`).
            if let (true, Element::Text { text, format, .. }, Element::Text { text: words, format: own, .. }) = (crate::fields::special(template).is_some(), &mut made, &*element) {
                text.clone_from(words); format.paragraphs.clone_from(&own.paragraphs); format.placeholder.clone_from(&own.placeholder);
            }
            *element = made;
        }
    };
    if let Some(master) = design.masters.iter_mut().find(|master| master.id == "preset-master") { settle(&mut master.elements, &preset.design.masters[0].elements); }
    for template in &preset.design.layouts {
        // One of an earlier version has other places, which are only scaled.
        if own.layouts.iter().any(|own| own.id == template.id && is_drawn(own, template)) { continue; }
        if let Some(layout) = design.layouts.iter_mut().find(|layout| layout.id == template.id && layout.master_id == "preset-master") { settle(&mut layout.elements, &template.elements); }
    }
    Ok(())
}

/// Applies a preset to a deck on the usual page, or to one whose templates have its size. The text of the deck is `by` times as large for its reader, whom
/// the warnings tell its sizes. `fields` stand on its master and its layouts where they were put (`fields::added`), and get their places in the preset. `moved` gets the
/// templates that have other places then, for `fields::step_aside_from`.
fn dress(deck: Deck, preset_id: &str, by: f64, fields: &BTreeSet<(Option<String>, String)>, moved: &mut BTreeSet<(String, u32)>) -> Result<(Deck, Vec<crate::export_static::RenderWarning>)> {
    let style = style(preset_id)?;
    let mut preset = build(style, Version::Second)?;
    let previous_design = deck.design.clone().unwrap_or_default();
    let (previous_preset, version) = identify(&previous_design)?.unzip();
    // Slides of the first templates have the look of their texts on the slide, and keep it. The same preset again has nothing new for them.
    // The slides that open, divide and close a deck of an earlier version take the layouts that the same preset has for them now.
    let other = previous_preset.as_ref().is_some_and(|previous| previous.id != preset_id || has_drawings(&previous_design, &previous.design));
    let pages = if other && version == Some(Version::Second) { crate::restage::remember(&deck) } else { Vec::new() };
    let starter = is_starter(&previous_design, USUAL)?;
    // Slides on a starter layout move to the preset's layout of the same name below, so no slide is left on what is dropped here.
    let dropped = |layout: &SlideLayout| starter && layout.master_id == STARTER;
    let ids: BTreeSet<String> = preset.design.layouts.iter().map(|layout| layout.id.clone()).collect();
    let retained_layouts = previous_design.layouts.iter().filter(|layout| !dropped(layout) && !ids.contains(&layout.id)).count();
    if previous_design.masters.len() - usize::from(starter) + usize::from(previous_preset.is_none()) > 8 || retained_layouts + ids.len() > crate::design::LAYOUTS { return Err(Error::Limit(format!("insufficient design capacity for the preset master and its {} layouts", ids.len()))); }
    if previous_design.layouts.iter().any(|layout| layout.master_id != "preset-master" && preset.design.layouts.iter().any(|entry| entry.id == layout.id)) { return Err(Error::Conflict("preset layout ID is already in use".into())); }
    let mut deck = crate::design::apply_theme(deck, preset.design.theme.clone())?;
    let mut design = deck.design.clone().unwrap_or_default();
    if let Some(previous) = previous_preset {
        let mut taken = BTreeSet::new();
        if let Some(master) = design.masters.iter().find(|master| master.id == "preset-master") {
            retain_additions("preset-master", &mut preset.design.masters[0].elements, &master.elements, &previous.design.masters[0].elements, &mut taken)?;
        }
        for template in &mut preset.design.layouts {
            if let Some(existing) = design.layouts.iter().find(|layout| layout.id == template.id) {
                let original = previous.design.layouts.iter().find(|layout| layout.id == template.id).ok_or_else(|| Error::Conflict("preset layout identity changed".into()))?;
                retain_additions(&existing.id, &mut template.elements, &existing.elements, &original.elements, &mut taken)?;
            }
        }
        make_room(&mut preset.design, taken);
    }
    design.masters.retain(|master| master.id != "preset-master" && !(starter && master.id == STARTER));
    // The layouts stay where the previous ones were. Without the starter layouts they come first, because a slide that names no layout gets the
    // look of the first one.
    let kept = |layout: &&SlideLayout| !dropped(layout) && !ids.contains(&layout.id);
    let before = if starter { 0 } else { design.layouts.iter().take_while(|layout| !ids.contains(&layout.id)).filter(kept).count() };
    design.layouts.retain(|layout| kept(&layout));
    design.theme = preset.design.theme;
    design.masters.extend(preset.design.masters);
    design.layouts.splice(before..before, preset.design.layouts);
    let page = (f64::from(deck.width), f64::from(deck.height));
    moved.extend(crate::fields::settle_added(&mut design, &mut deck.slides, fields, page, true));
    for slide in &mut deck.slides {
        let previous = slide.layout_id.as_deref().unwrap_or("blank");
        let role = previous.strip_prefix("preset-").unwrap_or(previous);
        let next = format!("preset-{role}");
        if ids.contains(&next) {
            // The master that the slide leaves can have a theme of its own, which nothing tells once the slide is on the other layout.
            if let Some(own) = &deck.design {
                let was = crate::design::layout_theme(own, slide.layout_id.as_deref());
                crate::composition_table::settle_slide_inks(slide, [was, &design.theme]);
            }
            slide.layout_id = Some(next);
            // A slide that was drawn on a page color of its own, such as the section slide of a deck without a preset, needs it for its text.
            // So does one that was drawn with a picture, on whatever ground.
            let own_page = slide.hide_master_graphics && !slide.inherit_background && slide.background.starts_with('@') && (slide.background != "@lt1" || slide.elements.iter().any(crate::stage_picture::is_picture));
            if !own_page { slide.inherit_background = true; }
        }
    }
    // The footer and the number of a design can have their places where the content of a slide reaches on a page of another size.
    let rows = design.layouts.iter().filter(|layout| layout.master_id == "preset-master").flat_map(|layout| layout.elements.iter().filter(|element| crate::fields::from_preset(element)).map(move |element| (layout, element)));
    moved.extend(rows.filter_map(|(layout, element)| Some((layout.id.clone(), crate::fields::special(element)?.index))));
    let mut deck = crate::design::update_design(deck, design)?;
    if pages.is_empty() && !deck.slides.iter().flat_map(|slide| &slide.elements).any(|element| crate::fields::special(element).is_some()) { return Ok((deck, Vec::new())); }
    let warnings = if pages.is_empty() { Vec::new() } else { crate::restage::restage(&pages, &previous_design, &mut deck, by)? };
    Ok((deck, warnings))
}