//! The colors of a presentation that another application wrote.
//!
//! DrawingML names a color in six ways and may change it afterwards: `<a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr>` is
//! the first accent, a quarter darker. The model has `@accent1` for a color of the theme and six digits for every other one. A theme color
//! without a change stays a theme color here, and a changed one becomes the color that it shows. The file goes on naming the theme color,
//! so such a color has to follow when the theme of the deck changes (`environment`).
//!
//! The changes apply in the order in which they stand (ECMA-376 part 1, 20.1.2.3). `lumMod`, `satMod`, `hueMod` and their kin work on hue,
//! saturation and luminance of the sRGB values, `shade` and `tint` on linear light. A saturation above 100% stays above it until the color
//! is mixed again. The tests hold these rules against the colors that Office shows for its own themes.

use crate::{design::{COLOR_KEYS, Theme}, native::{A, child}};
use roxmltree::Node;
use std::cell::Cell;

type Rgb = [f64; 3];

/// The colors of the theme that applies to a part, in the order of `COLOR_KEYS`. `other` marks those that a theme override of the part
/// redefines: `@slot` would name the color of the master there. `near` marks those that an override gives a color which is known only
/// nearly, so that whatever takes one says so. For the theme itself its own warning says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Palette { colors: [[u8; 3]; COLOR_KEYS.len()], other: u16, near: u16 }

thread_local! { static ACTIVE: Cell<Option<Palette>> = const { Cell::new(None) }; }

/// Restores the palette that was active before.
#[must_use]
pub(crate) struct PaletteGuard(Option<Palette>, std::marker::PhantomData<*const ()>);
impl Drop for PaletteGuard { fn drop(&mut self) { ACTIVE.with(|active| active.set(self.0)); } }

impl Palette {
    pub(crate) fn of(theme: &Theme) -> Self {
        Self { colors: COLOR_KEYS.map(|key| theme.colors.get(key).and_then(|value| digits(value)).unwrap_or_default()), other: 0, near: 0 }
    }

    /// This palette with the colors of a theme override (`a:themeOverride/a:clrScheme`).
    pub(crate) fn overridden(mut self, scheme: Node<'_, '_>) -> Self {
        for (index, key) in COLOR_KEYS.iter().enumerate() {
            let Some(paint) = child(scheme, A, key).and_then(Color::read).and_then(|color| color.resolve(None)) else { continue };
            let (value, slot) = (paint.rgb.map(byte), 1 << index);
            if value != self.colors[index] { self.colors[index] = value; self.other |= slot; }
            if paint.exact && paint.alpha == 1.0 { self.near &= !slot; } else { self.near |= slot; }
        }
        self
    }

    /// Reads the colors of a part with this palette. Without one, a color is read as the first reading has it (`reading`).
    #[cfg(test)]
    pub(crate) fn enter(self) -> PaletteGuard { Self::enter_opt(Some(self)) }

    pub(crate) fn enter_opt(palette: Option<Self>) -> PaletteGuard { PaletteGuard(ACTIVE.with(|active| active.replace(palette)), std::marker::PhantomData) }

    pub(crate) fn scoped() -> Option<Self> { ACTIVE.with(Cell::get) }
}

pub(crate) fn digits(value: &str) -> Option<[u8; 3]> {
    if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) { return None; }
    let part = |index: usize| u8::from_str_radix(&value[index..index + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}
/// A value that is a half but for the last digits of its calculation goes up, as the half would.
fn byte(value: f64) -> u8 { (value.clamp(0.0, 1.0) * 255.0 + 1e-6).round() as u8 }
pub(crate) fn unit(value: [u8; 3]) -> Rgb { value.map(|value| f64::from(value) / 255.0) }
pub(crate) fn linear(value: f64) -> f64 { if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) } }
fn encoded(value: f64) -> f64 { if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 } }
/// The luminance of linear light.
pub(crate) fn luminance([red, green, blue]: Rgb) -> f64 { 0.2126 * red + 0.7152 * green + 0.0722 * blue }

/// Hue, saturation and luminance, each from 0 to 1.
fn hsl(rgb: Rgb) -> [f64; 3] {
    let (maximum, minimum) = (rgb.iter().copied().fold(f64::MIN, f64::max), rgb.iter().copied().fold(f64::MAX, f64::min));
    let (range, luminance) = (maximum - minimum, (maximum + minimum) / 2.0);
    if range < 1e-9 { return [0.0, 0.0, luminance]; }
    let saturation = range / if luminance <= 0.5 { maximum + minimum } else { 2.0 - maximum - minimum };
    let [red, green, blue] = rgb;
    let hue = if maximum == red { (green - blue) / range } else if maximum == green { 2.0 + (blue - red) / range } else { 4.0 + (red - green) / range };
    [(hue / 6.0).rem_euclid(1.0), saturation, luminance]
}

fn rgb([hue, saturation, luminance]: [f64; 3]) -> Rgb {
    let upper = if luminance <= 0.5 { luminance * (1.0 + saturation) } else { luminance + saturation - luminance * saturation };
    let lower = 2.0 * luminance - upper;
    [hue + 1.0 / 3.0, hue, hue - 1.0 / 3.0].map(|place| {
        let place = place.rem_euclid(1.0);
        let value = if place < 1.0 / 6.0 { lower + (upper - lower) * 6.0 * place } else if place < 0.5 { upper } else if place < 2.0 / 3.0 { lower + (upper - lower) * (2.0 / 3.0 - place) * 6.0 } else { lower };
        value.clamp(0.0, 1.0)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change { Alpha, AlphaMod, AlphaOff, Lum, LumMod, LumOff, Sat, SatMod, SatOff, Hue, HueMod, HueOff, Shade, Tint, Comp, Inv, Gray, Unknown }

impl Change {
    fn of(name: &str) -> Self {
        match name {
            "alpha" => Self::Alpha, "alphaMod" => Self::AlphaMod, "alphaOff" => Self::AlphaOff,
            "lum" => Self::Lum, "lumMod" => Self::LumMod, "lumOff" => Self::LumOff,
            "sat" => Self::Sat, "satMod" => Self::SatMod, "satOff" => Self::SatOff,
            "hue" => Self::Hue, "hueMod" => Self::HueMod, "hueOff" => Self::HueOff,
            "shade" => Self::Shade, "tint" => Self::Tint, "comp" => Self::Comp, "inv" => Self::Inv, "gray" => Self::Gray,
            _ => Self::Unknown,
        }
    }

    /// The value that changes nothing, for a change that has one.
    fn neutral(self) -> Option<f64> {
        match self { Self::AlphaMod | Self::LumMod | Self::SatMod | Self::HueMod | Self::Shade | Self::Tint => Some(1.0), Self::AlphaOff | Self::LumOff | Self::SatOff | Self::HueOff => Some(0.0), _ => None }
    }
}

/// A percentage as a share: in thousandths, or with a sign as newer files may write it ("75%").
fn share(node: Node<'_, '_>, name: &str) -> Option<f64> {
    let value = node.attribute(name)?.trim();
    match value.strip_suffix('%') { Some(value) => value.trim().parse::<f64>().ok().map(|value| value / 100.0), None => value.parse::<f64>().ok().map(|value| value / 100_000.0) }.filter(|value| value.is_finite())
}
/// An angle in sixty thousandths of a degree as a share of the circle.
fn turn(node: Node<'_, '_>, name: &str) -> Option<f64> { node.attribute(name)?.trim().parse::<f64>().ok().map(|value| value / 21_600_000.0).filter(|value| value.is_finite()) }

#[derive(Clone, Debug, PartialEq)]
enum Base {
    Scheme(String),
    /// `phClr`: the color that a shape gives its style.
    Reference,
    /// The digits as the file writes them, where it does.
    Rgb(Rgb, Option<String>),
    /// A color of the system of which the file does not say what it was.
    Near(Rgb),
}

/// A color as it is written, for a place that may be read before it is known which colors apply to it, such as the styles of a theme.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Color { base: Base, changes: Vec<(Change, f64)> }

/// A color as it shows. `name` is the theme color or the digits of the file, until a change makes it another color. `exact` is `false`
/// where the file changes the color in a way that is not known here, or names one that each computer can have another way.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Paint { name: Option<String>, pub rgb: Rgb, pub alpha: f64, pub exact: bool }

impl Color {
    /// The color that stands below `parent`: a fill, a gradient stop, an effect or a reference to a style.
    pub(crate) fn read(parent: Node<'_, '_>) -> Option<Self> { Self::below(parent).next().and_then(Self::of) }

    /// All the colors that stand below `parent`, such as the two of a recolored picture.
    pub(crate) fn all(parent: Node<'_, '_>) -> Vec<Self> { Self::below(parent).filter_map(Self::of).collect() }

    fn below<'a, 'input>(parent: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> {
        parent.children().filter(|node| node.is_element() && node.tag_name().namespace() == Some(A) && ["schemeClr", "srgbClr", "sysClr", "prstClr", "scrgbClr", "hslClr"].contains(&node.tag_name().name()))
    }

    fn of(node: Node<'_, '_>) -> Option<Self> {
        let value = node.attribute("val");
        // The first reading knows the other kinds in some places only.
        if !["schemeClr", "srgbClr"].contains(&node.tag_name().name()) { crate::reading::touch(); }
        let base = match node.tag_name().name() {
            "schemeClr" => match value? { "phClr" => Base::Reference, slot => Base::Scheme(slot.into()) },
            "srgbClr" => Base::Rgb(unit(digits(value?)?), Some(value?.into())),
            // The color that the system of the writing application had. A file can leave it out and give the name alone. The color is known only
            // nearly then, also that of the paper and the ink: a contrast theme of Windows changes both.
            "sysClr" => match node.attribute("lastClr") {
                Some(last) => Base::Rgb(unit(digits(last)?), Some(last.into())),
                None => {
                    let (_, color) = SYSTEM.iter().find(|(name, _)| Some(*name) == value)?;
                    let [_, red, green, blue] = color.to_be_bytes();
                    Base::Near(unit([red, green, blue]))
                }
            },
            "prstClr" => Base::Rgb(unit(preset(value?)?), None),
            "scrgbClr" => Base::Rgb([share(node, "r")?, share(node, "g")?, share(node, "b")?].map(|value| encoded(value.clamp(0.0, 1.0))), None),
            _ => Base::Rgb(rgb([turn(node, "hue")?.rem_euclid(1.0), share(node, "sat")?.clamp(0.0, 1.0), share(node, "lum")?.clamp(0.0, 1.0)]), None),
        };
        let changes = node.children().filter(|node| node.is_element()).filter_map(|node| {
            let change = Change::of(node.tag_name().name());
            match change {
                Change::Comp | Change::Inv | Change::Gray | Change::Unknown => Some((change, 0.0)),
                Change::Hue | Change::HueOff => turn(node, "val").map(|value| (change, value)),
                _ => share(node, "val").map(|value| (change, value)),
            }
        }).filter(|(change, value)| change.neutral() != Some(*value)).collect();
        Some(Self { base, changes })
    }

    /// Whether this names a color of the system of which the file does not say what it was.
    pub(crate) fn is_guess(&self) -> bool { matches!(self.base, Base::Near(_)) }

    /// Whether this is the color that a shape gives its style, without a change.
    pub(crate) fn is_reference(&self) -> bool { self.base == Base::Reference && self.changes.is_empty() }

    /// The color with the palette and the color map of the part that is being read. `reference` is the color that `phClr` stands for.
    pub(crate) fn resolve(&self, reference: Option<&Paint>) -> Option<Paint> {
        let mut paint = match &self.base {
            Base::Reference => reference?.clone(),
            Base::Rgb(value, name) => Paint { name: name.clone(), rgb: *value, alpha: 1.0, exact: true },
            Base::Near(value) => Paint { name: None, rgb: *value, alpha: 1.0, exact: false },
            Base::Scheme(name) => {
                Palette::scoped()?;
                Paint::slot(COLOR_KEYS.iter().find(|key| **key == crate::design::color_slot(name))?)
            }
        };
        // Hue, saturation and luminance stay as they are between two changes of them.
        let mut mixed: Option<[f64; 3]> = None;
        for (change, value) in &self.changes {
            let value = *value;
            match change {
                Change::Alpha => { paint.alpha = value; continue; }
                // The first reading takes the first opacity that it finds.
                Change::AlphaMod => { crate::reading::touch(); paint.alpha *= value; continue; }
                Change::AlphaOff => { crate::reading::touch(); paint.alpha += value; continue; }
                Change::Unknown => { paint.exact = false; continue; }
                _ => paint.name = None,
            }
            if matches!(change, Change::Shade | Change::Tint | Change::Inv | Change::Gray) {
                let light = mixed.take().map_or(paint.rgb, rgb).map(linear);
                paint.rgb = match change {
                    Change::Shade => light.map(|part| part * value),
                    Change::Tint => light.map(|part| part * value + 1.0 - value),
                    Change::Inv => light.map(|part| 1.0 - part),
                    _ => [luminance(light); 3],
                }.map(|part| encoded(part.clamp(0.0, 1.0)));
                continue;
            }
            let parts = mixed.get_or_insert_with(|| hsl(paint.rgb));
            match change {
                Change::Lum => parts[2] = value, Change::LumMod => parts[2] *= value, Change::LumOff => parts[2] += value,
                Change::Sat => parts[1] = value, Change::SatMod => parts[1] *= value, Change::SatOff => parts[1] += value,
                Change::Hue => parts[0] = value, Change::HueMod => parts[0] *= value, Change::HueOff => parts[0] += value,
                _ => parts[0] += 0.5,
            }
            parts[0] = parts[0].rem_euclid(1.0); parts[1] = parts[1].max(0.0); parts[2] = parts[2].clamp(0.0, 1.0);
        }
        if let Some(parts) = mixed { paint.rgb = rgb(parts); }
        paint.alpha = paint.alpha.clamp(0.0, 1.0);
        Some(paint)
    }
}

impl Paint {
    /// A color of the theme by the name that its slot has in the model, or black where no theme applies.
    pub(crate) fn slot(name: &str) -> Self {
        let palette = Palette::scoped().unwrap_or(Palette { colors: Default::default(), other: 0, near: 0 });
        let index = COLOR_KEYS.iter().position(|key| *key == name).unwrap_or(0);
        let is = |marks: u16| marks & (1 << index) != 0;
        Self { name: (!is(palette.other)).then(|| format!("@{}", COLOR_KEYS[index])), rgb: unit(palette.colors[index]), alpha: 1.0, exact: !is(palette.near) }
    }

    /// What stands for a color that is not known, such as that of a photo: a gray on which black and white words have the same contrast.
    pub(crate) fn unknown(alpha: f64) -> Self { Self { name: Some("757575".into()), rgb: unit([0x75; 3]), alpha, exact: false } }

    /// The color as the model has it.
    pub(crate) fn value(&self) -> String {
        self.name.clone().unwrap_or_else(|| { crate::reading::touch(); self.rgb.map(byte).iter().map(|part| format!("{part:02X}")).collect() })
    }

    /// The mean of some colors by their weights. It is one of them where they are all the same.
    pub(crate) fn mean(paints: &[(Paint, f64)]) -> Option<Paint> {
        let (first, _) = paints.first()?;
        let total: f64 = paints.iter().map(|(_, weight)| weight).sum();
        if total <= 0.0 || paints.iter().all(|(paint, _)| paint.value() == first.value()) { return Some(first.clone()); }
        let sum = |part: &dyn Fn(&Paint) -> f64| paints.iter().map(|(paint, weight)| part(paint) * weight).sum::<f64>() / total;
        Some(Paint { name: None, rgb: [0, 1, 2].map(|index| sum(&|paint| paint.rgb[index])), alpha: sum(&|paint| paint.alpha), exact: paints.iter().all(|(paint, _)| paint.exact) })
    }
}

/// The color below `parent` for the second reading, and `None` for the first one or where nothing readable stands there.
pub(crate) fn read(parent: Node<'_, '_>) -> Option<Paint> { Palette::scoped()?; Color::read(parent)?.resolve(None) }

/// Whether this names a color of the theme and changes it.
pub(crate) fn is_changed(node: Node<'_, '_>) -> bool { node.has_tag_name((A, "schemeClr")) && node.children().any(|node| node.is_element()) }

/// The color below `parent` where that is a changed color of the theme: what it shows, and its XML for an element that AISlide writes.
pub(crate) fn changed(parent: Node<'_, '_>) -> Option<(Paint, String)> {
    let node = Color::below(parent).next().filter(|node| is_changed(*node))?;
    let paint = read(parent).filter(|paint| paint.name.is_none() && paint.exact)?;
    let value = |node: Node<'_, '_>| node.attribute("val").map_or_else(String::new, |value| format!(" val=\"{}\"", quick_xml::escape::escape(value)));
    let changes: String = node.children().filter(|node| node.is_element()).map(|change| format!("<a:{}{}/>", change.tag_name().name(), value(change))).collect();
    Some((paint, format!("<a:schemeClr{}>{changes}</a:schemeClr>", value(node))))
}

/// The names of `a:prstClr` are those of CSS, some of them shortened: `dkBlue`, `ltGray`, `medOrchid`.
fn preset(name: &str) -> Option<[u8; 3]> {
    let name = name.to_ascii_lowercase().replace("grey", "gray");
    let long = [("dk", "dark"), ("lt", "light"), ("med", "medium")].iter().find_map(|(short, long)| name.strip_prefix(short).filter(|_| !name.starts_with(long)).map(|rest| format!("{long}{rest}"))).unwrap_or(name);
    let index = PRESETS.binary_search_by(|(name, _)| (*name).cmp(long.as_str())).ok()?;
    let [_, red, green, blue] = PRESETS[index].1.to_be_bytes();
    Some([red, green, blue])
}

const PRESETS: [(&str, u32); 140] = [
    ("aliceblue", 0xF0F8FF), ("antiquewhite", 0xFAEBD7), ("aqua", 0x00FFFF), ("aquamarine", 0x7FFFD4), ("azure", 0xF0FFFF), ("beige", 0xF5F5DC), ("bisque", 0xFFE4C4), ("black", 0x000000),
    ("blanchedalmond", 0xFFEBCD), ("blue", 0x0000FF), ("blueviolet", 0x8A2BE2), ("brown", 0xA52A2A), ("burlywood", 0xDEB887), ("cadetblue", 0x5F9EA0), ("chartreuse", 0x7FFF00), ("chocolate", 0xD2691E),
    ("coral", 0xFF7F50), ("cornflowerblue", 0x6495ED), ("cornsilk", 0xFFF8DC), ("crimson", 0xDC143C), ("cyan", 0x00FFFF), ("darkblue", 0x00008B), ("darkcyan", 0x008B8B), ("darkgoldenrod", 0xB8860B),
    ("darkgray", 0xA9A9A9), ("darkgreen", 0x006400), ("darkkhaki", 0xBDB76B), ("darkmagenta", 0x8B008B), ("darkolivegreen", 0x556B2F), ("darkorange", 0xFF8C00), ("darkorchid", 0x9932CC), ("darkred", 0x8B0000),
    ("darksalmon", 0xE9967A), ("darkseagreen", 0x8FBC8F), ("darkslateblue", 0x483D8B), ("darkslategray", 0x2F4F4F), ("darkturquoise", 0x00CED1), ("darkviolet", 0x9400D3), ("deeppink", 0xFF1493), ("deepskyblue", 0x00BFFF),
    ("dimgray", 0x696969), ("dodgerblue", 0x1E90FF), ("firebrick", 0xB22222), ("floralwhite", 0xFFFAF0), ("forestgreen", 0x228B22), ("fuchsia", 0xFF00FF), ("gainsboro", 0xDCDCDC), ("ghostwhite", 0xF8F8FF),
    ("gold", 0xFFD700), ("goldenrod", 0xDAA520), ("gray", 0x808080), ("green", 0x008000), ("greenyellow", 0xADFF2F), ("honeydew", 0xF0FFF0), ("hotpink", 0xFF69B4), ("indianred", 0xCD5C5C),
    ("indigo", 0x4B0082), ("ivory", 0xFFFFF0), ("khaki", 0xF0E68C), ("lavender", 0xE6E6FA), ("lavenderblush", 0xFFF0F5), ("lawngreen", 0x7CFC00), ("lemonchiffon", 0xFFFACD), ("lightblue", 0xADD8E6),
    ("lightcoral", 0xF08080), ("lightcyan", 0xE0FFFF), ("lightgoldenrodyellow", 0xFAFAD2), ("lightgray", 0xD3D3D3), ("lightgreen", 0x90EE90), ("lightpink", 0xFFB6C1), ("lightsalmon", 0xFFA07A), ("lightseagreen", 0x20B2AA),
    ("lightskyblue", 0x87CEFA), ("lightslategray", 0x778899), ("lightsteelblue", 0xB0C4DE), ("lightyellow", 0xFFFFE0), ("lime", 0x00FF00), ("limegreen", 0x32CD32), ("linen", 0xFAF0E6), ("magenta", 0xFF00FF),
    ("maroon", 0x800000), ("mediumaquamarine", 0x66CDAA), ("mediumblue", 0x0000CD), ("mediumorchid", 0xBA55D3), ("mediumpurple", 0x9370DB), ("mediumseagreen", 0x3CB371), ("mediumslateblue", 0x7B68EE), ("mediumspringgreen", 0x00FA9A),
    ("mediumturquoise", 0x48D1CC), ("mediumvioletred", 0xC71585), ("midnightblue", 0x191970), ("mintcream", 0xF5FFFA), ("mistyrose", 0xFFE4E1), ("moccasin", 0xFFE4B5), ("navajowhite", 0xFFDEAD), ("navy", 0x000080),
    ("oldlace", 0xFDF5E6), ("olive", 0x808000), ("olivedrab", 0x6B8E23), ("orange", 0xFFA500), ("orangered", 0xFF4500), ("orchid", 0xDA70D6), ("palegoldenrod", 0xEEE8AA), ("palegreen", 0x98FB98),
    ("paleturquoise", 0xAFEEEE), ("palevioletred", 0xDB7093), ("papayawhip", 0xFFEFD5), ("peachpuff", 0xFFDAB9), ("peru", 0xCD853F), ("pink", 0xFFC0CB), ("plum", 0xDDA0DD), ("powderblue", 0xB0E0E6),
    ("purple", 0x800080), ("red", 0xFF0000), ("rosybrown", 0xBC8F8F), ("royalblue", 0x4169E1), ("saddlebrown", 0x8B4513), ("salmon", 0xFA8072), ("sandybrown", 0xF4A460), ("seagreen", 0x2E8B57),
    ("seashell", 0xFFF5EE), ("sienna", 0xA0522D), ("silver", 0xC0C0C0), ("skyblue", 0x87CEEB), ("slateblue", 0x6A5ACD), ("slategray", 0x708090), ("snow", 0xFFFAFA), ("springgreen", 0x00FF7F),
    ("steelblue", 0x4682B4), ("tan", 0xD2B48C), ("teal", 0x008080), ("thistle", 0xD8BFD8), ("tomato", 0xFF6347), ("turquoise", 0x40E0D0), ("violet", 0xEE82EE),
    ("wheat", 0xF5DEB3), ("white", 0xFFFFFF), ("whitesmoke", 0xF5F5F5), ("yellow", 0xFFFF00), ("yellowgreen", 0x9ACD32),
];

/// The names of `a:sysClr` (ECMA-376 part 1, 20.1.10.58), and the colors that `GetSysColor` answers for them on a Windows 11 on which nobody has
/// changed them. No document of Microsoft lists these values.
const SYSTEM: [(&str, u32); 30] = [
    ("scrollBar", 0xC8C8C8), ("background", 0x000000), ("activeCaption", 0x99B4D1), ("inactiveCaption", 0xBFCDDB), ("menu", 0xF0F0F0), ("window", 0xFFFFFF), ("windowFrame", 0x646464), ("menuText", 0x000000),
    ("windowText", 0x000000), ("captionText", 0x000000), ("activeBorder", 0xB4B4B4), ("inactiveBorder", 0xF4F7FC), ("appWorkspace", 0xABABAB), ("highlight", 0x0078D7), ("highlightText", 0xFFFFFF), ("btnFace", 0xF0F0F0),
    ("btnShadow", 0xA0A0A0), ("grayText", 0x6D6D6D), ("btnText", 0x000000), ("inactiveCaptionText", 0x000000), ("btnHighlight", 0xFFFFFF), ("3dDkShadow", 0x696969), ("3dLight", 0xE3E3E3), ("infoText", 0x000000),
    ("infoBk", 0xFFFFE1), ("hotLight", 0x0066CC), ("gradientActiveCaption", 0xB9D1EA), ("gradientInactiveCaption", 0xD7E4F2), ("menuHighlight", 0x3399FF), ("menuBar", 0xF0F0F0),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(accent: &str) -> Theme {
        let mut theme = Theme::default();
        for (key, value) in [("accent1", accent), ("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "44546A")] { theme.colors.insert(key.into(), value.into()); }
        theme
    }

    /// The color that `xml` shows with this first accent. `reference` is what `phClr` stands for.
    fn shown(accent: &str, xml: &str, reference: Option<&str>) -> Option<(String, f64)> {
        let (_colors, _map) = (Palette::of(&theme(accent)).enter(), crate::design::ColorMap::default().enter());
        let paint = |xml: &str, reference: Option<&Paint>| {
            let xml = format!("<fill xmlns:a=\"{A}\">{xml}</fill>");
            Color::read(crate::pptx::parse(&xml).unwrap().root_element()).and_then(|color| color.resolve(reference))
        };
        let reference = reference.map(|xml| paint(xml, None).unwrap());
        paint(xml, reference.as_ref()).map(|paint| (paint.value(), paint.alpha))
    }

    fn scheme(slot: &str, changes: &[(&str, &str)]) -> String {
        format!("<a:schemeClr val=\"{slot}\">{}</a:schemeClr>", changes.iter().map(|(name, value)| if value.is_empty() { format!("<a:{name}/>") } else { format!("<a:{name} val=\"{value}\"/>") }).collect::<String>())
    }

    #[test]
    fn a_theme_color_without_a_change_stays_one() {
        assert_eq!(shown("5B9BD5", &scheme("accent1", &[]), None), Some(("@accent1".into(), 1.0)));
        assert_eq!(shown("5B9BD5", &scheme("bg1", &[]), None), Some(("@lt1".into(), 1.0)));
        assert_eq!(shown("5B9BD5", &scheme("accent1", &[("lumMod", "100000"), ("lumOff", "0"), ("alpha", "40000")]), None), Some(("@accent1".into(), 0.4)));
        assert_eq!(shown("5B9BD5", &scheme("phClr", &[]), Some(&scheme("tx1", &[]))), Some(("@dk1".into(), 1.0)));
        assert_eq!(shown("5B9BD5", &scheme("phClr", &[]), None), None, "a style without a color of its shape");
        assert_eq!(shown("5B9BD5", &scheme("accent9", &[]), None), None);
    }

    /// The names and the values are those of the color menu of Office for its themes of 2013 and 2007, and of the outlines and fills of its
    /// default shapes.
    #[test]
    fn changed_theme_colors_are_those_of_office() {
        for (accent, changes, expected) in [
            ("5B9BD5", vec![("lumMod", "20000"), ("lumOff", "80000")], "DEEBF7"), ("5B9BD5", vec![("lumMod", "40000"), ("lumOff", "60000")], "BDD7EE"), ("5B9BD5", vec![("lumMod", "60000"), ("lumOff", "40000")], "9DC3E6"),
            ("5B9BD5", vec![("lumMod", "75000")], "2E75B6"), ("5B9BD5", vec![("lumMod", "50000")], "1F4E79"), ("4472C4", vec![("lumMod", "75000")], "2F5597"),
            ("5B9BD5", vec![("shade", "50000")], "41719C"), ("4472C4", vec![("shade", "50000")], "2F528F"), ("4F81BD", vec![("shade", "50000")], "385D8A"),
            ("4F81BD", vec![("shade", "51000"), ("satMod", "130000")], "2C5D98"), ("4F81BD", vec![("shade", "93000"), ("satMod", "130000")], "3C7BC7"), ("4F81BD", vec![("shade", "94000"), ("satMod", "135000")], "3A7CCB"),
            // A saturation above 100% is not cut before the color is mixed.
            ("4F81BD", vec![("tint", "50000"), ("satMod", "300000")], "A3C4FF"), ("4F81BD", vec![("tint", "37000"), ("satMod", "300000")], "BFD5FF"), ("4F81BD", vec![("tint", "15000"), ("satMod", "350000")], "E5EEFF"),
            ("5B9BD5", vec![("lumMod", "110000"), ("satMod", "105000"), ("tint", "67000")], "B1CBE9"), ("5B9BD5", vec![("lumMod", "105000"), ("satMod", "103000"), ("tint", "73000")], "A3C1E5"), ("5B9BD5", vec![("lumMod", "105000"), ("satMod", "109000"), ("tint", "81000")], "92B9E4"),
        ] {
            assert_eq!(shown(accent, &scheme("accent1", &changes), None).unwrap().0, expected, "{accent} {changes:?}");
            assert_eq!(shown(accent, &scheme("phClr", &changes), Some(&scheme("accent1", &[]))).unwrap().0, expected, "through a style: {accent} {changes:?}");
        }
        assert_eq!(shown("5B9BD5", &scheme("tx1", &[("lumMod", "65000"), ("lumOff", "35000")]), None).unwrap().0, "595959");
        assert_eq!(shown("5B9BD5", &scheme("bg1", &[("lumMod", "85000")]), None).unwrap().0, "D9D9D9");
        assert_eq!(shown("5B9BD5", &scheme("tx2", &[("lumMod", "20000"), ("lumOff", "80000")]), None).unwrap().0, "D6DCE5");
    }

    #[test]
    fn changes_apply_in_their_order() {
        assert_eq!(shown("333333", &scheme("accent1", &[("lumOff", "30000"), ("lumMod", "50000")]), None).unwrap().0, "404040");
        assert_eq!(shown("333333", &scheme("accent1", &[("lumMod", "50000"), ("lumOff", "30000")]), None).unwrap().0, "666666");
        // The reference is changed first, and the style changes what comes out.
        assert_eq!(shown("5B9BD5", &scheme("phClr", &[("lumMod", "60000")]), Some(&scheme("accent1", &[("lumMod", "50000")]))).unwrap().0, "132F49");
        assert_eq!(shown("5B9BD5", &scheme("phClr", &[("alphaMod", "50000")]), Some(&scheme("accent1", &[("alpha", "50000")]))).unwrap(), ("@accent1".into(), 0.25));
    }

    #[test]
    fn every_way_to_name_a_color_is_read() {
        for (xml, expected) in [
            ("<a:srgbClr val=\"aB12ef\"/>", "aB12ef"), ("<a:sysClr val=\"windowText\" lastClr=\"010203\"/>", "010203"), ("<a:sysClr val=\"window\"/>", "FFFFFF"),
            ("<a:prstClr val=\"dkSlateGray\"/>", "2F4F4F"), ("<a:prstClr val=\"ltGrey\"/>", "D3D3D3"), ("<a:prstClr val=\"medOrchid\"/>", "BA55D3"), ("<a:prstClr val=\"mediumOrchid\"/>", "BA55D3"), ("<a:prstClr val=\"black\"/>", "000000"),
            ("<a:scrgbClr r=\"100000\" g=\"0\" b=\"21586\"/>", "FF0080"), ("<a:hslClr hue=\"14400000\" sat=\"100000\" lum=\"50000\"/>", "0000FF"), ("<a:hslClr hue=\"0\" sat=\"100%\" lum=\"25%\"/>", "800000"),
            ("<a:srgbClr val=\"FF0000\"><a:comp/></a:srgbClr>", "00FFFF"), ("<a:srgbClr val=\"FF0000\"><a:inv/></a:srgbClr>", "00FFFF"), ("<a:srgbClr val=\"FF0000\"><a:gray/></a:srgbClr>", "7F7F7F"),
            ("<a:srgbClr val=\"FF0000\"><a:hueOff val=\"7200000\"/></a:srgbClr>", "00FF00"), ("<a:srgbClr val=\"FF0000\"><a:satOff val=\"-50000\"/></a:srgbClr>", "BF4040"), ("<a:srgbClr val=\"00FF00\"><a:hueMod val=\"50000\"/></a:srgbClr>", "FFFF00"),
        ] { assert_eq!(shown("5B9BD5", xml, None).map(|(value, _)| value).as_deref(), Some(expected), "{xml}"); }
        for xml in ["<a:srgbClr val=\"12\"/>", "<a:prstClr val=\"nocolor\"/>", "<a:sysClr val=\"nocolor\"/>", "<a:sysClr/>", ""] { assert_eq!(shown("5B9BD5", xml, None), None, "{xml}"); }
        assert!(PRESETS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn a_color_that_is_known_only_nearly_is_told() {
        let (_colors, _map) = (Palette::of(&theme("5B9BD5")).enter(), crate::design::ColorMap::default().enter());
        let nearly = |color: &str| {
            let xml = format!("<fill xmlns:a=\"{A}\">{color}</fill>");
            let paint = read(crate::pptx::parse(&xml).unwrap().root_element()).unwrap();
            (!paint.exact).then(|| paint.value())
        };
        assert_eq!([nearly(&scheme("accent1", &[("lumMod", "75000")])), nearly(&scheme("accent1", &[("gamma", "")]))], [None, Some("@accent1".into())]);
        // A color of the system has the value that the file gives it. Without one, each computer can have another.
        for (name, color) in SYSTEM {
            assert_eq!(nearly(&format!("<a:sysClr val=\"{name}\"/>")), Some(format!("{color:06X}")), "{name}");
            assert_eq!(nearly(&format!("<a:sysClr val=\"{name}\" lastClr=\"010203\"/>")), None, "{name}");
        }
        assert_eq!(shown("5B9BD5", "<a:sysClr val=\"btnFace\"><a:lumMod val=\"50000\"/></a:sysClr>", None).unwrap().0, "787878");
    }

    #[test]
    fn a_theme_override_gives_a_part_its_own_colors() {
        let xml = format!("<a:clrScheme xmlns:a=\"{A}\" name=\"Other\"><a:dk1><a:sysClr val=\"windowText\" lastClr=\"000000\"/></a:dk1><a:accent1><a:srgbClr val=\"FF0000\"/></a:accent1></a:clrScheme>");
        let document = crate::pptx::parse(&xml).unwrap();
        let _map = crate::design::ColorMap::default().enter();
        let _colors = Palette::of(&theme("5B9BD5")).overridden(document.root_element()).enter();
        let value = |slot: &str| { let xml = format!("<fill xmlns:a=\"{A}\">{}</fill>", scheme(slot, &[])); read(crate::pptx::parse(&xml).unwrap().root_element()).unwrap().value() };
        assert_eq!([value("accent1"), value("tx1"), value("accent2")], ["FF0000", "@dk1", "@accent2"]);
    }

    /// Whatever takes a color of an override that is known only nearly is drawn only nearly, also with a change, and where the color is by chance that
    /// of the theme. An override closer to the part takes the place of the one before.
    #[test]
    fn a_theme_override_says_which_of_its_colors_are_only_near() {
        let _map = crate::design::ColorMap::default().enter();
        let with = |palette: Palette, colors: &[(&str, &str)]| {
            let slots: String = colors.iter().map(|(slot, color)| format!("<a:{slot}>{color}</a:{slot}>")).collect();
            let xml = format!("<a:clrScheme xmlns:a=\"{A}\" name=\"Other\">{slots}</a:clrScheme>");
            palette.overridden(crate::pptx::parse(&xml).unwrap().root_element())
        };
        let shown = |palette: Palette, slot: &str, changes: &[(&str, &str)]| {
            let _colors = palette.enter();
            let xml = format!("<fill xmlns:a=\"{A}\">{}</fill>", scheme(slot, changes));
            let paint = read(crate::pptx::parse(&xml).unwrap().root_element()).unwrap();
            (paint.value(), paint.exact)
        };
        let system = |name: &str, more: &str| format!("<a:sysClr val=\"{name}\"{more}/>");
        let theme = Palette::of(&theme("5B9BD5"));
        let layout = with(theme, &[("accent1", &system("btnFace", "")), ("accent2", &system("btnFace", " lastClr=\"112233\"")), ("dk1", &system("windowText", "")), ("accent3", "<a:srgbClr val=\"445566\"><a:alpha val=\"40000\"/></a:srgbClr>")]);
        assert_eq!(shown(layout, "accent1", &[]), ("F0F0F0".into(), false));
        assert_eq!(shown(layout, "accent1", &[("lumMod", "50000")]), ("787878".into(), false));
        assert_eq!(shown(layout, "accent2", &[]), ("112233".into(), true));
        assert_eq!(shown(layout, "tx1", &[]), ("@dk1".into(), false));
        assert_eq!(shown(layout, "accent3", &[]), ("445566".into(), false));
        assert_eq!(shown(layout, "accent4", &[]), ("@accent4".into(), true));
        let slide = with(layout, &[("accent1", "<a:srgbClr val=\"FF0000\"/>")]);
        assert_eq!((shown(slide, "accent1", &[]), shown(slide, "tx1", &[]).1), (("FF0000".into(), true), false));
    }

    #[test]
    fn nothing_is_read_without_a_palette() {
        let xml = format!("<fill xmlns:a=\"{A}\"><a:srgbClr val=\"FF0000\"/></fill>");
        assert_eq!(read(crate::pptx::parse(&xml).unwrap().root_element()), None);
        let _colors = Palette::of(&theme("5B9BD5")).enter();
        { let _none = Palette::enter_opt(None); assert_eq!(read(crate::pptx::parse(&xml).unwrap().root_element()), None); }
        assert!(read(crate::pptx::parse(&xml).unwrap().root_element()).is_some());
    }
}
