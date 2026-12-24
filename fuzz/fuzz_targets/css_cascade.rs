//! Any text as a style sheet, and what is after U+0001 as a `style` attribute, for a
//! small page: nothing may panic or take long, no `var()` may be left, and the same
//! must come out twice.
#![no_main]

use libfuzzer_sys::fuzz_target;
use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_page::parse_document;
use otf_browser_style::{
    Cascade, Cascaded, CustomProperties, Origin, Page, PageState, Rules, StyleSheet,
};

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
    let run = || {
        let rules = Rules::new(&sheets, &device);
        let mut cascade = Cascade::new(&rules, 1_000_000);
        let mut custom = CustomProperties::default();
        let mut out = String::new();
        for (node, _) in document.descendants(document.root()) {
            let Some(element) = page.element(node) else {
                continue;
            };
            let Ok(style) = cascade.style(element, &custom) else {
                break;
            };
            for value in style.custom.values() {
                assert_eq!(value.values().has_variables(), Some(false));
            }
            for (property, value) in &style.properties {
                if let Cascaded::Value(value) = value {
                    assert_eq!(value.values().has_variables(), Some(false));
                    out += &format!("{}:{};", property.name(), value.values().text());
                }
            }
            custom = style.custom;
        }
        out
    };
    assert_eq!(run(), run());
});
