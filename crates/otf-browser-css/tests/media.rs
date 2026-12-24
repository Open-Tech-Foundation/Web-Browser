//! Media queries: what the public tests do in loops, which `scripts/check-media.py`
//! cannot read, and what a page may learn.

#![forbid(unsafe_code)]

use otf_browser_css::{Contrast, Device, FontSizes, MediaAnswer, Source, Units};

fn device(width: f64, height: f64) -> Device {
    let font = FontSizes::assumed(16.0);
    Device {
        units: Units {
            font,
            root_font: font,
            width,
            height,
        },
        pixel_ratio: 1.0,
        is_dark: false,
        reduces_motion: false,
        contrast: Contrast::Any,
        has_scripts: false,
    }
}

/// The answer to the one query there is.
fn answer(device: &Device, query: &str) -> MediaAnswer {
    let source = Source::new(query);
    let mut answers = device.answers(&source.values());
    let answer = answers.next();
    assert!(answers.next().is_none(), "{query}");
    answer.unwrap_or(MediaAnswer::Yes)
}

#[track_caller]
fn check(device: &Device, query: &str, expected: bool) {
    let expected = if expected {
        MediaAnswer::Yes
    } else {
        MediaAnswer::No
    };
    assert_eq!(answer(device, query), expected, "{query}");
}

#[test]
fn sizes_compare_in_every_way_they_can_be_written() {
    let device = device(117.0, 76.0);
    for (name, size) in [
        ("width", 117),
        ("height", 76),
        ("device-width", 117),
        ("device-height", 76),
    ] {
        for value in size - 2..=size + 2 {
            check(&device, &format!("({name}: {value}px)"), size == value);
            check(&device, &format!("({name} = {value}px)"), size == value);
            check(&device, &format!("(min-{name}: {value}px)"), size >= value);
            check(&device, &format!("(max-{name}: {value}px)"), size <= value);
            check(&device, &format!("({name} < {value}px)"), size < value);
            check(&device, &format!("({name}<={value}px)"), size <= value);
            check(&device, &format!("({name} > {value}px)"), size > value);
            check(&device, &format!("({name} >= {value}px)"), size >= value);
            check(&device, &format!("({value}px < {name})"), value < size);
            check(&device, &format!("({value}px >= {name})"), value >= size);
            check(&device, &format!("({value}px = {name})"), value == size);
            for other in size - 2..=size + 2 {
                let query = format!("({value}px < {name} <= {other}px)");
                check(&device, &query, value < size && size <= other);
                let query = format!("({value}px >= {name} > {other}px)");
                check(&device, &query, value >= size && size > other);
            }
        }
        for query in [
            format!("(min-{name})"),
            format!("(min-{name} > 1px)"),
            format!("({name} > = 1px)"),
            format!("(1px < {name} > 1px)"),
            format!("(1px = {name} = 1px)"),
            format!("(1px < 2px < {name})"),
            format!("({name}: 1)"),
            format!("({name}: 1s)"),
            format!("({name}: 1px 1px)"),
            format!("({name}: 10%)"),
        ] {
            assert_eq!(answer(&device, &query), MediaAnswer::Unknown, "{query}");
        }
    }
    check(&device, "(width: calc(1in + 21px))", true);
    check(&device, "(width > -1px)", true);
    check(&device, "(width <= -1px)", false);
    check(&device, "(min-width: 7.3125em)", true);
    check(&device, "(min-width: 7.32rem)", false);
    check(&super_device(), "(width: 2.54cm)", true);
}

fn super_device() -> Device {
    device(96.0, 96.0)
}

#[test]
fn ratios_and_resolutions() {
    let mut device = device(160.0, 90.0);
    check(&device, "(aspect-ratio: 16/9)", true);
    check(&device, "(aspect-ratio > 16/10)", true);
    check(&device, "(1 < aspect-ratio < 2)", true);
    check(&device, "(max-aspect-ratio: 1/0)", true);
    check(&device, "(orientation: landscape)", true);
    device.pixel_ratio = 2.0;
    for resolution in [
        "2x",
        "2dppx",
        "192dpi",
        "calc(192dpcm / 2.54)",
        "calc(1x + 96dpi)",
    ] {
        check(&device, &format!("(resolution: {resolution})"), true);
    }
    check(&device, "(min-resolution: 1.5dppx)", true);
    check(&device, "(resolution < infinite)", true);
}

#[test]
fn a_page_learns_only_what_the_device_says() {
    let same_for_all = "(color: 8) and (color-index: 0) and (monochrome: 0) \
        and (color-gamut: srgb) and (dynamic-range: standard) and (hover) and (any-hover) \
        and (pointer: fine) and (any-pointer: fine) and (update: fast) \
        and (display-mode: browser) and (forced-colors: none) and (inverted-colors: none) \
        and (prefers-reduced-transparency: no-preference) \
        and (prefers-reduced-data: no-preference)";
    let mut device = device(800.0, 600.0);
    check(&device, same_for_all, true);
    let quiet = "(prefers-color-scheme: light) and (scripting: none) \
        and (not (prefers-reduced-motion)) and (not (prefers-contrast)) and (not (scripting))";
    check(&device, quiet, true);
    // No others are known, vendors' own ones included.
    for name in [
        "-webkit-device-pixel-ratio",
        "-moz-touch-enabled",
        "battery",
        "device-memory",
    ] {
        assert_eq!(answer(&device, &format!("({name})")), MediaAnswer::Unknown);
    }

    device.is_dark = true;
    device.reduces_motion = true;
    device.contrast = Contrast::More;
    device.has_scripts = true;
    let shared = "(prefers-color-scheme: dark) and (prefers-reduced-motion) \
        and (prefers-contrast: more) and (scripting: enabled)";
    check(&device, shared, true);
    check(&device, same_for_all, true);
}

#[test]
fn hostile_queries_end_soon() {
    let device = device(800.0, 600.0);
    let nested = |open: &str, depth| format!("{}width{}", open.repeat(depth), ")".repeat(depth));
    check(&device, &nested("(", 30), true);
    // Deeper is not understood, and does not overflow the stack.
    for open in ["(", "(not (", "((width) and (", "(f("] {
        let source = Source::new(&nested(open, 50_000));
        assert!(!device.matches(&source.values()), "{open}");
    }
    let long = "(width) and ".repeat(50_000) + "(width)";
    check(&device, &long, true);
    let many = Source::new(&"(height: 1px),".repeat(50_000));
    assert_eq!(device.answers(&many.values()).count(), 50_001);
}
