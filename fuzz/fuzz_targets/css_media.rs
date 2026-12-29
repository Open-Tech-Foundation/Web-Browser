//! Any text as media queries: nothing may panic or take long, and `not` must turn
//! each answer around.
//!
//! An input counts as one that reaches this if it has a query that is valid.
#![no_main]

use libfuzzer_sys::fuzz_target;
use otf_browser_css::{Contrast, Device, FontSizes, MediaAnswer, Source, Units};
use otf_browser_fuzz::record;

fuzz_target!(|bytes: &[u8]| {
    let css = String::from_utf8_lossy(bytes);
    let font = FontSizes::assumed(16.0);
    let device = Device {
        units: Units {
            font,
            root_font: font,
            width: 800.0,
            height: 600.0,
        },
        pixel_ratio: 2.0,
        is_dark: true,
        reduces_motion: false,
        contrast: Contrast::Any,
        has_scripts: false,
    };
    let source = Source::new(&css);
    let answers: Vec<MediaAnswer> = device.answers(&source.values()).collect();
    let any = answers.is_empty() || answers.contains(&MediaAnswer::Yes);
    assert_eq!(device.matches(&source.values()), any);
    record(answers.iter().any(|answer| *answer != MediaAnswer::Invalid));

    // Not of `css` alone: `update` is a kind of device, and `(update)` a feature.
    let answers = |query: String| -> Vec<MediaAnswer> {
        device.answers(&Source::new(&query).values()).collect()
    };
    let plain = answers(format!("({css}\n)"));
    let negated = answers(format!("not ({css}\n)"));
    if let ([plain], [negated]) = (&plain[..], &negated[..]) {
        // If the brackets are closed too early, only one of the two can be valid.
        if *negated != MediaAnswer::Invalid {
            let expected = match plain {
                MediaAnswer::Yes => MediaAnswer::No,
                MediaAnswer::No => MediaAnswer::Yes,
                other => *other,
            };
            assert_eq!(*negated, expected);
        }
    }
});
