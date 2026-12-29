//! Pages made to be deep, wide or slow end with the error of a limit. The largest of them
//! are in `scripts/check-hostile.py`, which also looks at time and memory.

#![forbid(unsafe_code)]
#![allow(clippy::expect_used, reason = "for tests")]

mod common;

use common::{lay_out, lay_out_document};
use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_dom::{NodeData, NodeId};
use otf_browser_layout::LimitReached;
use otf_browser_page::{Fonts, style_all};
use otf_browser_page::{LAYOUT_WORK, STYLE_WORK, parse_document};
use otf_browser_style::{Origin, PageState, Rules, StyleSheet};

/// Boxes inside each other, more than the parser allows, as scripts can make them. Their
/// styles take turns.
fn deep(styles: &[&str], depth: usize) -> Result<(), LimitReached> {
    let pattern: String = styles
        .iter()
        .map(|s| format!("<div style='{s}'>"))
        .collect();
    let mut document = parse_document(&format!("<body>{pattern}x")).expect("a page");
    let is_div = |node: &NodeId| document.element(*node).is_some_and(|e| e.is_html("div"));
    let nodes = document.descendants(document.root()).map(|(node, _)| node);
    let pattern: Vec<NodeId> = nodes.filter(is_div).collect();
    let elements: Vec<NodeData> = pattern
        .iter()
        .filter_map(|node| document.data(*node).cloned())
        .collect();
    let mut last = *pattern.last().expect("a style");
    for data in elements.iter().cycle().take(depth) {
        let node = document.create(data.clone()).expect("few nodes");
        document.append(node, last).expect("a place");
        last = node;
    }
    // Less work than the browser allows, which would take a debug build long.
    lay_out_document(document, LAYOUT_WORK / 30).map(drop)
}

/// Boxes of a kind are laid out far deeper than a page can write them, and end at a limit
/// after that. The stack of a test is 2 MiB, so anything that calls itself would crash.
fn check_deep(styles: &[&str]) {
    assert_eq!(deep(styles, 2000), Ok(()), "{styles:?}");
    match deep(styles, 17_000) {
        // These do not ask for a box inside another one.
        Ok(()) => assert!(matches!(styles, ["display:inline" | "display:contents"])),
        Err(limit) => assert!(
            matches!(limit, LimitReached::Depth | LimitReached::Work),
            "{styles:?}: {limit}"
        ),
    }
}

#[test]
fn deep_blocks_and_lines_end() {
    for style in [
        "",
        "overflow:hidden;margin:1px 0",
        "display:inline-block",
        "display:inline",
        "display:contents",
    ] {
        check_deep(&[style]);
    }
}

#[test]
fn deep_boxes_out_of_the_flow_end() {
    for style in [
        "float:left",
        "position:absolute;inset:1px",
        "position:relative;left:1px",
    ] {
        check_deep(&[style]);
    }
}

#[test]
fn deep_flexboxes_and_grids_end() {
    for style in [
        "display:flex",
        "display:flex;flex-direction:column;height:50%",
        "display:grid",
        "display:grid;grid-template-columns:auto 1fr;align-items:baseline",
    ] {
        check_deep(&[style]);
    }
}

#[test]
fn deep_tables_end() {
    check_deep(&["display:table"]);
    check_deep(&["display:table-cell"]);
}

#[test]
fn deep_boxes_of_many_kinds_end() {
    check_deep(&[
        "display:flex",
        "display:grid;height:50%",
        "display:table",
        "float:right",
    ]);
}

#[test]
fn small_pieces_of_work_add_up() {
    // Each takes a cell in many rows, which is little work, and memory each time.
    let items = "<i style='grid-area:1/1/span 9000/2'></i>".repeat(2000);
    let html = format!("<div style='display:grid'>{items}");
    assert_eq!(lay_out(&html, 20_000).err(), Some(LimitReached::Work));
}

#[test]
fn long_paragraphs_are_too_much_work() {
    let page = |length: usize| format!("<p>{}", "a".repeat(length));
    assert_eq!(
        lay_out(&page((4 << 20) + 1), u64::MAX).err(),
        Some(LimitReached::Work)
    );
    assert!(lay_out(&page(100_000), LAYOUT_WORK).is_ok());
}

/// The limit of Fonts ends the page with our own error, whichever call reaches it.
#[test]
fn a_call_to_fonts_that_is_too_much_work_ends_the_page() {
    let limit = |html: &str| lay_out(html, u64::MAX).err();
    for html in [
        format!("<p>{}", "word ".repeat(100_000)),
        format!("<p style='float:left'>{}", "word ".repeat(100_000)),
        format!("<pre>{}", "a\n".repeat(100_000)),
        format!("<p>{}", "<b style='padding:1px'>a</b>".repeat(100_000)),
    ] {
        assert_eq!(limit(&html), Some(LimitReached::Work), "{}", &html[..30]);
    }
    // The limit is for each paragraph, and not for the page.
    let short = format!("<p>{}</p>", "word ".repeat(2000)).repeat(20);
    assert_eq!(limit(&short), None);
}

/// The limit that the styles of a page reach.
fn style_limit(html: &str, css: &str, work: u64) -> Option<otf_browser_style::LimitReached> {
    let document = parse_document(html).expect("a page");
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
    let sheets = [StyleSheet::new(css, Origin::Author)];
    let rules = Rules::new(&sheets, &device);
    let state = PageState::default();
    style_all(&document, &state, &rules, &Fonts::bundled(), work).err()
}

#[test]
fn styles_have_limits() {
    use otf_browser_style::LimitReached;
    assert_eq!(
        style_limit("<p>".repeat(1000).as_str(), "p{color:red}", STYLE_WORK),
        None
    );
    // Every element has a copy of all the custom properties, and one more.
    let many: String = (0..5000).map(|i| format!("--a{i}:{i};")).collect();
    let html = format!("<div>{}", "<p>".repeat(3000));
    let css = format!("div{{{many}}} p{{--b:1}}");
    assert_eq!(
        style_limit(&html, &css, STYLE_WORK),
        Some(LimitReached::Memory)
    );
    // All in one element.
    let many: String = (0..20_000).map(|i| format!("--a{i}:var(--b);")).collect();
    let css = format!("p{{--b:{};{many}}}", "a ".repeat(30_000));
    assert_eq!(
        style_limit("<p>", &css, STYLE_WORK),
        Some(LimitReached::Memory)
    );
    // Every rule matches every element.
    let css = "*{color:red}".repeat(1000);
    let html = "<p>".repeat(1000);
    assert_eq!(
        style_limit(&html, &css, 1_000_000),
        Some(LimitReached::Work)
    );
}

#[test]
fn equal_styles_are_shared() {
    let laid = lay_out("<p id=a>a</p><p id=b>b</p>", LAYOUT_WORK).expect("a small page");
    let style = |id: &str| {
        let source = laid.fragment_of(id).source;
        let laid_box = laid.layout.boxes().get(source).expect("a box");
        std::sync::Arc::clone(&laid_box.style.boxes)
    };
    assert!(std::sync::Arc::ptr_eq(&style("a"), &style("b")));
}
