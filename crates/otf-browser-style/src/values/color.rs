use std::fmt;

use otf_browser_css::{TokenKind, Value, Values};

use super::number::{Decimal, alpha, angle, number_or_percentage};
use super::{Reader, eat_sign, eat_word, optional};

/// A colour, in the terms it was written in: those of `lab()` and the like are turned
/// into those of the screen when they are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Color {
    /// That of the text.
    Current,
    /// Red, green and blue, each a whole number up to 255, and how much covers what is
    /// below, up to 1.
    Rgb([f64; 3], f64),
    /// In another space. What is `none` counts as zero, except when colours are mixed.
    Other(ColorSpace, [Option<f64>; 3], Option<f64>),
}

/// What the three numbers of a colour mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "they are the names of the standard")]
pub enum ColorSpace {
    Lab,
    Lch,
    Oklab,
    Oklch,
    Srgb,
    SrgbLinear,
    DisplayP3,
    DisplayP3Linear,
    A98Rgb,
    ProphotoRgb,
    Rec2020,
    XyzD50,
    XyzD65,
}

/// The spaces that `color()` takes.
const SPACES: [(&str, ColorSpace); 10] = [
    ("srgb", ColorSpace::Srgb),
    ("srgb-linear", ColorSpace::SrgbLinear),
    ("display-p3", ColorSpace::DisplayP3),
    ("display-p3-linear", ColorSpace::DisplayP3Linear),
    ("a98-rgb", ColorSpace::A98Rgb),
    ("prophoto-rgb", ColorSpace::ProphotoRgb),
    ("rec2020", ColorSpace::Rec2020),
    ("xyz-d50", ColorSpace::XyzD50),
    ("xyz-d65", ColorSpace::XyzD65),
    ("xyz", ColorSpace::XyzD65),
];

impl Color {
    /// Black.
    pub const BLACK: Self = Self::Rgb([0.0; 3], 1.0);
    /// Nothing at all.
    pub const TRANSPARENT: Self = Self::Rgb([0.0; 3], 0.0);
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Current => f.write_str("currentcolor"),
            Self::Rgb([r, g, b], alpha) => {
                let [r, g, b] = [r, g, b].map(|part| Decimal(*part));
                if *alpha == 1.0 {
                    write!(f, "rgb({r}, {g}, {b})")
                } else {
                    write!(f, "rgba({r}, {g}, {b}, {})", Decimal(*alpha))
                }
            }
            Self::Other(space, parts, alpha) => {
                match space {
                    ColorSpace::Lab => f.write_str("lab(")?,
                    ColorSpace::Lch => f.write_str("lch(")?,
                    ColorSpace::Oklab => f.write_str("oklab(")?,
                    ColorSpace::Oklch => f.write_str("oklch(")?,
                    space => {
                        let name = SPACES.iter().find(|(_, other)| other == space);
                        write!(f, "color({} ", name.map_or("", |(name, _)| name))?;
                    }
                }
                let show = |part: Option<f64>| match part {
                    Some(part) => Decimal(part).to_string(),
                    None => "none".to_owned(),
                };
                f.write_str(&parts.map(show).join(" "))?;
                if *alpha != Some(1.0) {
                    write!(f, " / {}", show(*alpha))?;
                }
                f.write_str(")")
            }
        }
    }
}

pub(crate) fn color(values: &mut Values<'_>, reader: &Reader) -> Option<Color> {
    match values.take_one()?.only()? {
        Value::Token(TokenKind::Hash { name, .. }) => hex(name),
        Value::Token(TokenKind::Ident(name)) => named(&name.to_ascii_lowercase()),
        Value::Function(name, inside) => function(&name.to_ascii_lowercase(), inside, reader),
        _ => None,
    }
}

fn hex(digits: &str) -> Option<Color> {
    let digits: Vec<u32> = digits
        .chars()
        .map(|c| c.to_digit(16))
        .collect::<Option<_>>()?;
    let short = |digit: &u32| f64::from(digit.saturating_mul(17));
    let long = |pair: &[u32]| {
        pair.iter()
            .fold(0.0, |total, digit| total * 16.0 + f64::from(*digit))
    };
    let parts: Vec<f64> = match digits.len() {
        3 | 4 => digits.iter().map(short).collect(),
        6 | 8 => digits.chunks(2).map(long).collect(),
        _ => return None,
    };
    match parts[..] {
        [r, g, b] => Some(Color::Rgb([r, g, b], 1.0)),
        [r, g, b, alpha] => Some(Color::Rgb([r, g, b], alpha / 255.0)),
        _ => None,
    }
}

fn named(name: &str) -> Option<Color> {
    match name {
        "currentcolor" => return Some(Color::Current),
        "transparent" => return Some(Color::TRANSPARENT),
        _ => {}
    }
    let found = NAMES.binary_search_by(|(other, _)| (*other).cmp(name)).ok();
    let system = || SYSTEM.iter().find(|(other, _)| *other == name);
    let (_, rgb) = found.and_then(|at| NAMES.get(at)).or_else(system)?;
    let [_, r, g, b] = rgb.to_be_bytes().map(f64::from);
    Some(Color::Rgb([r, g, b], 1.0))
}

/// Takes one of the numbers of a colour, or `none`. Percentages are of `all`.
fn part(values: &mut Values<'_>, reader: &Reader, all: f64) -> Option<Option<f64>> {
    if eat_word(values, "none") {
        return Some(None);
    }
    let (value, is_percentage) = number_or_percentage(values, reader)?;
    Some(Some(if is_percentage {
        value * all / 100.0
    } else {
        value
    }))
}

/// Takes the hue of a colour, in degrees.
fn hue(values: &mut Values<'_>, reader: &Reader) -> Option<Option<f64>> {
    if eat_word(values, "none") {
        return Some(None);
    }
    let hue = optional(values, reader, angle).or_else(|| {
        optional(values, reader, |values, reader| {
            super::number::number_from(values, reader, f64::NEG_INFINITY)
        })
    })?;
    Some(Some(hue.rem_euclid(360.0)))
}

/// Takes `/` and how much a colour covers, if they are there, up to the end.
fn rest(values: &mut Values<'_>, reader: &Reader) -> Option<Option<f64>> {
    let result = if !eat_sign(values, '/') {
        Some(1.0)
    } else if eat_word(values, "none") {
        None
    } else {
        Some(alpha(values, reader)?)
    };
    values.skip_whitespace();
    values.is_empty().then_some(result)
}

fn function(name: &str, mut inside: Values<'_>, reader: &Reader) -> Option<Color> {
    let values = &mut inside;
    if values.contains(&TokenKind::Comma) {
        return with_commas(name, values, reader);
    }
    let positive = |part: Option<f64>| part.map(|part| part.max(0.0));
    let (space, parts) = match name {
        "rgb" | "rgba" => {
            let mut next = || part(values, reader, 255.0);
            let parts = [next()?, next()?, next()?];
            let alpha = rest(values, reader)?;
            return Some(rgb(parts.map(|part| part.unwrap_or(0.0)), alpha));
        }
        "hsl" | "hsla" | "hwb" => {
            let hue = hue(values, reader)?;
            let parts = [part(values, reader, 100.0)?, part(values, reader, 100.0)?];
            let [a, b] = parts.map(|part| part.unwrap_or(0.0));
            let convert = if name == "hwb" { hwb } else { hsl };
            let color = convert(hue.unwrap_or(0.0), a, b);
            return Some(rgb(color, rest(values, reader)?));
        }
        "lab" | "oklab" => {
            let (space, light, all) = if name == "lab" {
                (ColorSpace::Lab, 100.0, 125.0)
            } else {
                (ColorSpace::Oklab, 1.0, 0.4)
            };
            let lightness = part(values, reader, light)?.map(|part| part.clamp(0.0, light));
            let mut next = || part(values, reader, all);
            (space, [lightness, next()?, next()?])
        }
        "lch" | "oklch" => {
            let (space, light, all) = if name == "lch" {
                (ColorSpace::Lch, 100.0, 150.0)
            } else {
                (ColorSpace::Oklch, 1.0, 0.4)
            };
            let lightness = part(values, reader, light)?.map(|part| part.clamp(0.0, light));
            let chroma = positive(part(values, reader, all)?);
            (space, [lightness, chroma, hue(values, reader)?])
        }
        "color" => {
            let name = values.take_one()?.as_word()?.to_ascii_lowercase();
            let (_, space) = SPACES.iter().find(|(other, _)| *other == name)?;
            let mut next = || part(values, reader, 1.0);
            (*space, [next()?, next()?, next()?])
        }
        _ => return None,
    };
    Some(Color::Other(space, parts, rest(values, reader)?))
}

/// The older way of writing them, where `none` is not known, and numbers and
/// percentages do not mix.
fn with_commas(name: &str, values: &Values<'_>, reader: &Reader) -> Option<Color> {
    let parts: Vec<Values<'_>> = values.split_commas().collect();
    // Nothing after a last comma is not valid here.
    let commas = values
        .clone()
        .filter(|value| matches!(value, Value::Token(TokenKind::Comma)))
        .count();
    if commas.checked_add(1) != Some(parts.len()) {
        return None;
    }
    let (first, second, third, last) = match &parts[..] {
        [a, b, c] => (a, b, c, None),
        [a, b, c, d] => (a, b, c, Some(d)),
        _ => return None,
    };
    let alpha = match last {
        Some(last) => super::whole(last, reader, alpha)?,
        None => 1.0,
    };
    let number = |values| super::whole(values, reader, number_or_percentage);
    match name {
        "rgb" | "rgba" => {
            let parts = [number(first)?, number(second)?, number(third)?];
            let is_percentage = parts[0].1;
            if parts.iter().any(|(_, other)| *other != is_percentage) {
                return None;
            }
            let scale = if is_percentage { 2.55 } else { 1.0 };
            Some(rgb(parts.map(|(value, _)| value * scale), Some(alpha)))
        }
        "hsl" | "hsla" => {
            let hue = super::whole(first, reader, hue).flatten()?;
            let percentage = |values| number(values).filter(|(_, is)| *is).map(|(value, _)| value);
            let color = hsl(hue, percentage(second)?, percentage(third)?);
            Some(rgb(color, Some(alpha)))
        }
        _ => None,
    }
}

fn rgb(parts: [f64; 3], alpha: Option<f64>) -> Color {
    // Percentages do not come out exactly, and halves are to be rounded up.
    let whole = |part: f64| (part + 0.5 + 1e-9).floor().clamp(0.0, 255.0);
    Color::Rgb(parts.map(whole), alpha.unwrap_or(0.0))
}

/// Red, green and blue, up to 255, from a hue in degrees and two percentages.
fn hsl(hue: f64, saturation: f64, lightness: f64) -> [f64; 3] {
    let saturation = saturation.max(0.0) / 100.0;
    let lightness = lightness / 100.0;
    let reach = saturation * lightness.min(1.0 - lightness);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + hue / 30.0) % 12.0;
        255.0 * (lightness - reach * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0))
    })
}

fn hwb(hue: f64, white: f64, black: f64) -> [f64; 3] {
    let (white, black) = (white.max(0.0) / 100.0, black.max(0.0) / 100.0);
    let both = white + black;
    if both >= 1.0 {
        return [255.0 * white / both; 3];
    }
    hsl(hue, 100.0, 50.0).map(|part| part * (1.0 - both) + 255.0 * white)
}

/// The colours of a system. They are the same for all, whatever theirs has.
const SYSTEM: [(&str, u32); 19] = [
    ("accentcolor", 0x00_66cc),
    ("accentcolortext", 0xff_ffff),
    ("activetext", 0xff_0000),
    ("buttonborder", 0x76_7676),
    ("buttonface", 0xef_efef),
    ("buttontext", 0x00_0000),
    ("canvas", 0xff_ffff),
    ("canvastext", 0x00_0000),
    ("field", 0xff_ffff),
    ("fieldtext", 0x00_0000),
    ("graytext", 0x80_8080),
    ("highlight", 0xb5_d5ff),
    ("highlighttext", 0x00_0000),
    ("linktext", 0x00_00ee),
    ("mark", 0xff_ff00),
    ("marktext", 0x00_0000),
    ("selecteditem", 0x00_66cc),
    ("selecteditemtext", 0xff_ffff),
    // Links that were visited look as the others do.
    ("visitedtext", 0x00_00ee),
];

/// The names of colours, in order.
const NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xf0_f8ff),
    ("antiquewhite", 0xfa_ebd7),
    ("aqua", 0x00_ffff),
    ("aquamarine", 0x7f_ffd4),
    ("azure", 0xf0_ffff),
    ("beige", 0xf5_f5dc),
    ("bisque", 0xff_e4c4),
    ("black", 0x00_0000),
    ("blanchedalmond", 0xff_ebcd),
    ("blue", 0x00_00ff),
    ("blueviolet", 0x8a_2be2),
    ("brown", 0xa5_2a2a),
    ("burlywood", 0xde_b887),
    ("cadetblue", 0x5f_9ea0),
    ("chartreuse", 0x7f_ff00),
    ("chocolate", 0xd2_691e),
    ("coral", 0xff_7f50),
    ("cornflowerblue", 0x64_95ed),
    ("cornsilk", 0xff_f8dc),
    ("crimson", 0xdc_143c),
    ("cyan", 0x00_ffff),
    ("darkblue", 0x00_008b),
    ("darkcyan", 0x00_8b8b),
    ("darkgoldenrod", 0xb8_860b),
    ("darkgray", 0xa9_a9a9),
    ("darkgreen", 0x00_6400),
    ("darkgrey", 0xa9_a9a9),
    ("darkkhaki", 0xbd_b76b),
    ("darkmagenta", 0x8b_008b),
    ("darkolivegreen", 0x55_6b2f),
    ("darkorange", 0xff_8c00),
    ("darkorchid", 0x99_32cc),
    ("darkred", 0x8b_0000),
    ("darksalmon", 0xe9_967a),
    ("darkseagreen", 0x8f_bc8f),
    ("darkslateblue", 0x48_3d8b),
    ("darkslategray", 0x2f_4f4f),
    ("darkslategrey", 0x2f_4f4f),
    ("darkturquoise", 0x00_ced1),
    ("darkviolet", 0x94_00d3),
    ("deeppink", 0xff_1493),
    ("deepskyblue", 0x00_bfff),
    ("dimgray", 0x69_6969),
    ("dimgrey", 0x69_6969),
    ("dodgerblue", 0x1e_90ff),
    ("firebrick", 0xb2_2222),
    ("floralwhite", 0xff_faf0),
    ("forestgreen", 0x22_8b22),
    ("fuchsia", 0xff_00ff),
    ("gainsboro", 0xdc_dcdc),
    ("ghostwhite", 0xf8_f8ff),
    ("gold", 0xff_d700),
    ("goldenrod", 0xda_a520),
    ("gray", 0x80_8080),
    ("green", 0x00_8000),
    ("greenyellow", 0xad_ff2f),
    ("grey", 0x80_8080),
    ("honeydew", 0xf0_fff0),
    ("hotpink", 0xff_69b4),
    ("indianred", 0xcd_5c5c),
    ("indigo", 0x4b_0082),
    ("ivory", 0xff_fff0),
    ("khaki", 0xf0_e68c),
    ("lavender", 0xe6_e6fa),
    ("lavenderblush", 0xff_f0f5),
    ("lawngreen", 0x7c_fc00),
    ("lemonchiffon", 0xff_facd),
    ("lightblue", 0xad_d8e6),
    ("lightcoral", 0xf0_8080),
    ("lightcyan", 0xe0_ffff),
    ("lightgoldenrodyellow", 0xfa_fad2),
    ("lightgray", 0xd3_d3d3),
    ("lightgreen", 0x90_ee90),
    ("lightgrey", 0xd3_d3d3),
    ("lightpink", 0xff_b6c1),
    ("lightsalmon", 0xff_a07a),
    ("lightseagreen", 0x20_b2aa),
    ("lightskyblue", 0x87_cefa),
    ("lightslategray", 0x77_8899),
    ("lightslategrey", 0x77_8899),
    ("lightsteelblue", 0xb0_c4de),
    ("lightyellow", 0xff_ffe0),
    ("lime", 0x00_ff00),
    ("limegreen", 0x32_cd32),
    ("linen", 0xfa_f0e6),
    ("magenta", 0xff_00ff),
    ("maroon", 0x80_0000),
    ("mediumaquamarine", 0x66_cdaa),
    ("mediumblue", 0x00_00cd),
    ("mediumorchid", 0xba_55d3),
    ("mediumpurple", 0x93_70db),
    ("mediumseagreen", 0x3c_b371),
    ("mediumslateblue", 0x7b_68ee),
    ("mediumspringgreen", 0x00_fa9a),
    ("mediumturquoise", 0x48_d1cc),
    ("mediumvioletred", 0xc7_1585),
    ("midnightblue", 0x19_1970),
    ("mintcream", 0xf5_fffa),
    ("mistyrose", 0xff_e4e1),
    ("moccasin", 0xff_e4b5),
    ("navajowhite", 0xff_dead),
    ("navy", 0x00_0080),
    ("oldlace", 0xfd_f5e6),
    ("olive", 0x80_8000),
    ("olivedrab", 0x6b_8e23),
    ("orange", 0xff_a500),
    ("orangered", 0xff_4500),
    ("orchid", 0xda_70d6),
    ("palegoldenrod", 0xee_e8aa),
    ("palegreen", 0x98_fb98),
    ("paleturquoise", 0xaf_eeee),
    ("palevioletred", 0xdb_7093),
    ("papayawhip", 0xff_efd5),
    ("peachpuff", 0xff_dab9),
    ("peru", 0xcd_853f),
    ("pink", 0xff_c0cb),
    ("plum", 0xdd_a0dd),
    ("powderblue", 0xb0_e0e6),
    ("purple", 0x80_0080),
    ("rebeccapurple", 0x66_3399),
    ("red", 0xff_0000),
    ("rosybrown", 0xbc_8f8f),
    ("royalblue", 0x41_69e1),
    ("saddlebrown", 0x8b_4513),
    ("salmon", 0xfa_8072),
    ("sandybrown", 0xf4_a460),
    ("seagreen", 0x2e_8b57),
    ("seashell", 0xff_f5ee),
    ("sienna", 0xa0_522d),
    ("silver", 0xc0_c0c0),
    ("skyblue", 0x87_ceeb),
    ("slateblue", 0x6a_5acd),
    ("slategray", 0x70_8090),
    ("slategrey", 0x70_8090),
    ("snow", 0xff_fafa),
    ("springgreen", 0x00_ff7f),
    ("steelblue", 0x46_82b4),
    ("tan", 0xd2_b48c),
    ("teal", 0x00_8080),
    ("thistle", 0xd8_bfd8),
    ("tomato", 0xff_6347),
    ("turquoise", 0x40_e0d0),
    ("violet", 0xee_82ee),
    ("wheat", 0xf5_deb3),
    ("white", 0xff_ffff),
    ("whitesmoke", 0xf5_f5f5),
    ("yellow", 0xff_ff00),
    ("yellowgreen", 0x9a_cd32),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_in_order() {
        assert!(NAMES.is_sorted_by(|(a, _), (b, _)| a < b));
        let orange = Color::Rgb([255.0, 165.0, 0.0], 1.0);
        assert_eq!(named("orange"), Some(orange));
    }
}
