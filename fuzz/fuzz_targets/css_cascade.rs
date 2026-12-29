//! Any text as a style sheet, and what is after U+0001 as a `style` attribute, for a
//! small page: nothing may panic or take long, no `var()` may be left, and the same
//! values must come out twice.
//!
//! An input counts as one that reaches this if it changes a value of an element.
#![no_main]

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_fuzz::record;
use otf_browser_page::parse_document;
use otf_browser_style::{Cascade, Origin, Page, PageState, Property, Rules, Style, StyleSheet};

fuzz_target!(|bytes: &[u8]| {
    let text = String::from_utf8_lossy(bytes);
    let (css, attribute) = text.split_once('\u{1}').unwrap_or((&text, ""));
    let attribute = attribute.replace('&', "&amp;").replace('"', "&quot;");
    let html = format!("<body class=a><p id=b style=\"{attribute}\">x<a class='a c'>y");
    let document = parse_document(&html).unwrap();
    let state = PageState::default();
    let page = Page::new(&document, &state);
    let font = FontSizes::assumed(16.0);
    let device = Device {
        units: Units {
            font,
            root_font: font,
            width: 800.0,
            height: 600.0,
        },
        pixel_ratio: 1.0,
        is_dark: false,
        reduces_motion: false,
        contrast: Contrast::Any,
        has_scripts: false,
    };
    let user_agent = StyleSheet::new(
        "p { color: red; --a: b } a { all: unset }",
        Origin::UserAgent,
    );
    let sheets = [user_agent, StyleSheet::new(css, Origin::Author)];
    let run = |sheets: &[StyleSheet]| {
        let rules = Rules::new(sheets, &device);
        let mut cascade = Cascade::new(&rules, 1_000_000);
        let mut parent: Option<Style> = None;
        let mut out = String::new();
        // Each is taken as the parent of the next, which is as good as any other.
        for (node, _) in document.descendants(document.root()) {
            let Some(element) = page.element(node) else {
                continue;
            };
            let Ok(style) = cascade.style(element, parent.as_ref()) else {
                break;
            };
            for value in style.custom.values() {
                assert_eq!(value.values().has_variables(), Some(false));
            }
            for property in Property::ALL {
                out += &style.computed.show(*property);
                out.push(';');
            }
            parent = Some(style);
        }
        out
    };
    let out = run(&sheets);
    assert_eq!(out, run(&sheets));
    // Without the input: only the first style sheet, and no attribute.
    static PLAIN: OnceLock<String> = OnceLock::new();
    if css.is_empty() && attribute.is_empty() {
        PLAIN.get_or_init(|| out.clone());
    }
    record(PLAIN.get().is_some_and(|plain| *plain != out));
});
