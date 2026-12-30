//! Colours of CSS as those of 2D-Engine.

use otf_2d_engine_color::{Color as Drawn, linear_to_srgb, srgb_to_linear};
use otf_browser_style::values::{Color, ColorSpace};

type Three = [f64; 3];

/// A colour to draw with. What sRGB cannot show stops at its edge.
pub(crate) fn drawn(color: &Color, current: &Color) -> Drawn {
    let color = if *color == Color::Current {
        current
    } else {
        color
    };
    let (linear, alpha) = match color {
        Color::Current => ([0.0; 3], 1.0),
        Color::Rgb(parts, alpha) => (parts.map(|part| decode(part / 255.0)), *alpha),
        Color::Other(space, parts, alpha) => {
            let parts = parts.map(|part| part.unwrap_or(0.0));
            (linear(*space, parts), alpha.unwrap_or(0.0))
        }
    };
    let [r, g, b] = linear.map(narrow);
    Drawn::from_rgba_f32(r, g, b, narrow(alpha))
}

/// A colour between two, at `t` from 0 to 1, mixed as 2D-Engine mixes those of gradients: as
/// they are stored, and by how much each covers.
#[allow(clippy::cast_possible_truncation, reason = "it is between 0 and 1")]
pub(crate) fn mix(from: Drawn, to: Drawn, t: f64) -> Drawn {
    let t = t.clamp(0.0, 1.0) as f32;
    let between = |from: f32, to: f32| from + (to - from) * t;
    let alpha = between(from.a, to.a);
    if alpha <= 0.0 {
        return Drawn::TRANSPARENT;
    }
    let stored = |part: f32, alpha: f32| {
        if alpha > 0.0 {
            linear_to_srgb(part / alpha) * alpha
        } else {
            0.0
        }
    };
    let part = |a: f32, b: f32| srgb_to_linear(between(stored(a, from.a), stored(b, to.a)) / alpha);
    Drawn::from_rgba_f32(
        part(from.r, to.r),
        part(from.g, to.g),
        part(from.b, to.b),
        alpha,
    )
}

/// The same colour, but darker: for borders that look carved.
pub(crate) fn darker(color: Drawn) -> Drawn {
    let part = |part: f32| part * 0.4;
    Drawn::from_premul_f32(
        part(color.r),
        part(color.g),
        part(color.b),
        color.a,
        color.space,
    )
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "it is between 0 and 1, and need not be more exact"
)]
fn narrow(part: f64) -> f32 {
    if part.is_nan() {
        0.0
    } else {
        part.clamp(0.0, 1.0) as f32
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "2D-Engine takes such numbers"
)]
fn decode(part: f64) -> f64 {
    f64::from(srgb_to_linear(part as f32))
}

/// A colour of a space as linear sRGB, which can be outside of 0 to 1. The numbers are those
/// of CSS Color 4.
fn linear(space: ColorSpace, parts: Three) -> Three {
    let [a, b, c] = parts;
    let polar = |lightness: f64, chroma: f64, hue: f64| {
        let (sin, cos) = hue.to_radians().sin_cos();
        [lightness, chroma * cos, chroma * sin]
    };
    let power = |by: f64| move |part: f64| part.abs().powf(by).copysign(part);
    match space {
        ColorSpace::Srgb => parts.map(decode),
        ColorSpace::SrgbLinear => parts,
        ColorSpace::DisplayP3 => from_xyz(times(&P3, parts.map(decode))),
        ColorSpace::DisplayP3Linear => from_xyz(times(&P3, parts)),
        ColorSpace::A98Rgb => from_xyz(times(&A98, parts.map(power(563.0 / 256.0)))),
        ColorSpace::ProphotoRgb => {
            let decode = |part: f64| {
                if part.abs() <= 16.0 / 512.0 {
                    part / 16.0
                } else {
                    power(1.8)(part)
                }
            };
            from_xyz(times(&D50_TO_D65, times(&PROPHOTO, parts.map(decode))))
        }
        ColorSpace::Rec2020 => from_xyz(times(&REC2020, parts.map(power(2.4)))),
        ColorSpace::XyzD50 => from_xyz(times(&D50_TO_D65, parts)),
        ColorSpace::XyzD65 => from_xyz(parts),
        ColorSpace::Lab => lab(parts),
        ColorSpace::Lch => lab(polar(a, b, c)),
        ColorSpace::Oklab => oklab(parts),
        ColorSpace::Oklch => oklab(polar(a, b, c)),
    }
}

fn from_xyz(parts: Three) -> Three {
    times(&XYZ_TO_SRGB, parts)
}

fn lab([lightness, a, b]: Three) -> Three {
    const KAPPA: f64 = 24389.0 / 27.0;
    const EPSILON: f64 = 216.0 / 24389.0;
    let y = (lightness + 16.0) / 116.0;
    let (x, z) = (a / 500.0 + y, y - b / 200.0);
    let part = |part: f64| {
        let cube = part * part * part;
        if cube > EPSILON {
            cube
        } else {
            (116.0 * part - 16.0) / KAPPA
        }
    };
    let y = if lightness > KAPPA * EPSILON {
        y * y * y
    } else {
        lightness / KAPPA
    };
    let white = [0.3457 / 0.3585, 1.0, (1.0 - 0.3457 - 0.3585) / 0.3585];
    let [wide, high, deep] = white;
    from_xyz(times(
        &D50_TO_D65,
        [part(x) * wide, y * high, part(z) * deep],
    ))
}

fn oklab(parts: Three) -> Three {
    let cones = times(&OKLAB_TO_CONES, parts).map(|part| part * part * part);
    from_xyz(times(&CONES_TO_XYZ, cones))
}

fn times(matrix: &[Three; 3], [x, y, z]: Three) -> Three {
    matrix.map(|[a, b, c]| a * x + b * y + c * z)
}

const XYZ_TO_SRGB: [Three; 3] = [
    [12831.0 / 3959.0, -329.0 / 214.0, -1974.0 / 3959.0],
    [
        -851781.0 / 878810.0,
        1648619.0 / 878810.0,
        36519.0 / 878810.0,
    ],
    [705.0 / 12673.0, -2585.0 / 12673.0, 705.0 / 667.0],
];
const P3: [Three; 3] = [
    [
        608311.0 / 1250200.0,
        189793.0 / 714400.0,
        198249.0 / 1000160.0,
    ],
    [
        35783.0 / 156275.0,
        247089.0 / 357200.0,
        198249.0 / 2500400.0,
    ],
    [0.0, 32229.0 / 714400.0, 5220557.0 / 5000800.0],
];
const A98: [Three; 3] = [
    [
        573536.0 / 994567.0,
        263643.0 / 1420810.0,
        187206.0 / 994567.0,
    ],
    [
        591459.0 / 1989134.0,
        6239551.0 / 9945670.0,
        374412.0 / 4972835.0,
    ],
    [
        53769.0 / 1989134.0,
        351524.0 / 4972835.0,
        4929758.0 / 4972835.0,
    ],
];
const REC2020: [Three; 3] = [
    [
        63426534.0 / 99577255.0,
        20160776.0 / 139408157.0,
        47086771.0 / 278816314.0,
    ],
    [
        26158966.0 / 99577255.0,
        472592308.0 / 697040785.0,
        8267143.0 / 139408157.0,
    ],
    [0.0, 19567812.0 / 697040785.0, 295819943.0 / 278816314.0],
];
const PROPHOTO: [Three; 3] = [
    [
        0.797_766_646_449_006_4,
        0.135_181_297_400_538_16,
        0.031_347_733_821_472_2,
    ],
    [
        0.288_074_825_889_140_9,
        0.711_835_234_289_078_3,
        0.000_089_939_821_780_73,
    ],
    [0.0, 0.0, 0.825_104_602_511_046_2],
];
const D50_TO_D65: [Three; 3] = [
    [
        0.955_473_421_488_075,
        -0.023_098_454_948_764_71,
        0.063_259_243_200_570_72,
    ],
    [
        -0.028_369_709_333_863_7,
        1.009_995_398_081_304_1,
        0.021_041_441_191_917_323,
    ],
    [
        0.012_314_014_864_481_998,
        -0.020_507_649_298_898_964,
        1.330_365_926_242_124,
    ],
];
const OKLAB_TO_CONES: [Three; 3] = [
    [1.0, 0.396_337_777_376_174_9, 0.215_803_757_309_913_6],
    [1.0, -0.105_561_345_815_658_6, -0.063_854_172_825_813_3],
    [1.0, -0.089_484_177_529_811_9, -1.291_485_548_019_409_2],
];
const CONES_TO_XYZ: [Three; 3] = [
    [
        1.226_879_875_845_924_3,
        -0.557_814_994_460_217_1,
        0.281_391_045_665_964_7,
    ],
    [
        -0.040_575_745_214_800_8,
        1.112_286_803_280_317,
        -0.071_711_058_065_516_4,
    ],
    [
        -0.076_372_936_674_660_1,
        -0.421_493_332_402_243_2,
        1.586_924_019_836_781_6,
    ],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_of_other_spaces_become_srgb() {
        let check = |space, parts: Three, expected: [u8; 4]| {
            let color = Color::Other(space, parts.map(Some), Some(1.0));
            let found = drawn(&color, &Color::BLACK).to_srgb8();
            // The numbers below are rounded, which can make a difference of one.
            let is_near = found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1);
            assert!(is_near, "{space:?}: {found:?}, not {expected:?}");
        };
        // Red, green and white, from the examples and conversions of CSS Color 4.
        check(ColorSpace::Srgb, [1.0, 0.5, 0.0], [255, 128, 0, 255]);
        check(ColorSpace::Lab, [100.0, 0.0, 0.0], [255, 255, 255, 255]);
        check(
            ColorSpace::Lab,
            [46.2775, -47.5621, 48.5837],
            [0, 128, 0, 255],
        );
        check(
            ColorSpace::Lch,
            [46.2775, 67.9892, 134.3912],
            [0, 128, 0, 255],
        );
        check(
            ColorSpace::Oklab,
            [0.51975, -0.1403, 0.10768],
            [0, 128, 0, 255],
        );
        check(
            ColorSpace::Oklch,
            [0.51975, 0.17686, 142.495],
            [0, 128, 0, 255],
        );
        check(
            ColorSpace::DisplayP3,
            [0.21604, 0.49418, 0.13151],
            [0, 128, 0, 255],
        );
        check(
            ColorSpace::A98Rgb,
            [0.28154, 0.49781, 0.11639],
            [0, 128, 0, 255],
        );
        check(
            ColorSpace::ProphotoRgb,
            [0.230479, 0.395789, 0.129968],
            [0, 128, 0, 255],
        );
        check(
            ColorSpace::XyzD65,
            [0.07719, 0.15438, 0.02573],
            [0, 128, 0, 255],
        );
        check(
            ColorSpace::XyzD50,
            [0.08312, 0.154746, 0.020961],
            [0, 128, 0, 255],
        );
        for space in [
            ColorSpace::Srgb,
            ColorSpace::SrgbLinear,
            ColorSpace::DisplayP3,
            ColorSpace::DisplayP3Linear,
            ColorSpace::A98Rgb,
            ColorSpace::ProphotoRgb,
            ColorSpace::Rec2020,
        ] {
            check(space, [1.0; 3], [255; 4]);
        }
        // One that sRGB does not have.
        check(ColorSpace::DisplayP3, [0.0, 1.0, 0.0], [0, 255, 0, 255]);
    }
}
