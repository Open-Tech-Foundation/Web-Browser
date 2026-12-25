//! What the values of a parsed page come to: what the tests of others do not cover.

#![forbid(unsafe_code)]

use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_dom::NodeId;
use otf_browser_page::parse_document;
use otf_browser_style::values::{AutoLength, LengthPercentage, Size};
use otf_browser_style::{Cascade, Origin, Page, PageState, Property, Rules, Style, StyleSheet};

/// The style of the element whose ID is `t`, with the browser's own style sheet.
#[allow(clippy::expect_used, clippy::panic, reason = "for tests")]
fn style(css: &str, html: &str, pixel_ratio: f64) -> Style {
    let document = parse_document(html).expect("a page");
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
        pixel_ratio,
        is_dark: false,
        reduces_motion: false,
        contrast: Contrast::Any,
        has_scripts: false,
    };
    let sheets = [
        StyleSheet::user_agent(),
        StyleSheet::new(css, Origin::Author),
    ];
    let rules = Rules::new(&sheets, &device);
    let mut cascade = Cascade::new(&rules, 1_000_000);
    let mut all: Vec<(NodeId, Style)> = Vec::new();
    for (node, _) in document.descendants(document.root()) {
        let Some(element) = page.element(node) else {
            continue;
        };
        let parent = document
            .parent(node)
            .and_then(|parent| all.iter().rev().find(|(other, _)| *other == parent));
        let style = cascade
            .style(element, parent.map(|(_, style)| style))
            .expect("within the budget");
        let data = document.element(node).expect("an element");
        if data.attribute("id") == Some("t") {
            return style;
        }
        all.push((node, style));
    }
    panic!("no element has the ID")
}

/// The values of a property or a shorthand.
fn show(style: &Style, name: &str) -> String {
    let properties = Property::all_of(name).into_iter();
    let values: Vec<String> = properties.map(|p| style.computed.show(p)).collect();
    values.join(" ")
}

fn check(css: &str, html: &str, expected: &[(&str, &str)]) {
    let style = style(css, html, 1.0);
    for (name, value) in expected {
        assert_eq!(show(&style, name), *value, "{name} with {css} on {html}");
    }
}

#[test]
fn lengths_are_of_the_right_font() {
    let css = "html{font-size:20px} body{font-size:2rem} \
        #t{width:1em; font-size:.5em; height:1rem; line-height:2; margin:1lh 1vw 1rlh}";
    // `em` is of the parent only in `font-size`, whatever the order.
    let expected = [
        ("font-size", "20px"),
        ("width", "20px"),
        ("height", "20px"),
        ("margin", "40px 8px 24px 8px"),
    ];
    check(css, "<p id=t>", &expected);
    // On the root itself, `rem` is of the initial size in `font-size`, and then of its own.
    let css = "html{font-size:2rem; width:1rem}";
    check(
        css,
        "<html id=t>",
        &[("font-size", "32px"), ("width", "32px")],
    );
    let css = "div{line-height:30px} #t{line-height:2lh; height:1lh}";
    check(
        css,
        "<div><p id=t>",
        &[("line-height", "60px"), ("height", "60px")],
    );
}

#[test]
fn what_is_inherited() {
    let css = "div{color:red; line-height:1.5; width:10px; border:2px solid; font:italic 10px a}
        div{line-height:150%; text-indent:10%}";
    let expected = [
        ("color", "rgb(255, 0, 0)"),
        // The length and not the percentage is passed on.
        ("line-height", "15px"),
        ("text-indent", "10%"),
        ("font-style", "italic"),
        ("width", "auto"),
        ("border-width", "0px 0px 0px 0px"),
    ];
    check(css, "<div><b id=t style='font-size:40px'>", &expected);
    let css = "div{width:10px; color:red} #t{width:inherit; color:initial}";
    check(
        css,
        "<div><b id=t>",
        &[("width", "10px"), ("color", "rgb(0, 0, 0)")],
    );
    let css = "div{color:red} #t{color:currentcolor; border-top-color:currentcolor}";
    let expected = [
        ("color", "rgb(255, 0, 0)"),
        ("border-top-color", "currentcolor"),
    ];
    check(css, "<div><b id=t>", &expected);
}

#[test]
fn logical_properties_follow_the_direction() {
    let css = "#t{margin-inline-start:1px; margin-inline-end:2px; padding-inline:3px 4px}";
    let sides = |left: &str| {
        format!(
            "0px {} 0px {left}",
            if left == "1px" { "2px" } else { "1px" }
        )
    };
    for (html, left, padding) in [
        ("<div id=t>", "1px", "0px 4px 0px 3px"),
        ("<div id=t dir=rtl>", "2px", "0px 3px 0px 4px"),
        ("<div dir=rtl><div id=t>", "2px", "0px 3px 0px 4px"),
    ] {
        check(css, html, &[("margin", &sides(left)), ("padding", padding)]);
    }
    // The last one wins, whichever way it was written.
    let html = "<div id=t dir=rtl>";
    let css =
        "#t{margin-left:1px; margin-inline-end:2px} #t{margin-right:3px; margin-inline:4px 5px}";
    check(css, html, &[("margin", "0px 4px 0px 5px")]);
    let css = "#t{margin-inline-end:2px; margin-left:1px}";
    check(css, html, &[("margin", "0px 0px 0px 1px")]);
}

#[test]
fn variables_in_shorthands() {
    let css = "#t{--two:1px 2px; margin:0 var(--two); border:var(--line); --line:solid red 4px}";
    let expected = [
        ("margin", "0px 1px 2px 1px"),
        ("border-top-width", "4px"),
        ("border-left-color", "rgb(255, 0, 0)"),
    ];
    check(css, "<div id=t>", &expected);
    // If it is not valid, all of it is unset, and what was before does not come back.
    let css = "div{margin:9px; font:italic 9px a} #t{--a:red; margin:var(--a); font:var(--a)}";
    let html = "<div><div id=t>";
    let expected = [
        ("margin", "0px 0px 0px 0px"),
        ("font-size", "9px"),
        ("font-style", "italic"),
    ];
    check(css, html, &expected);
    let css = "div{flex:2 3 4px} #t{flex:var(--none, inherit)}";
    check(css, html, &[("flex", "2 3 4px")]);
    let css = "#t{--a:none; flex:var(--a); flex-grow:5}";
    check(css, html, &[("flex", "5 0 auto")]);
}

#[test]
fn boxes_that_can_only_be_blocks() {
    for (css, expected) in [
        ("#t{float:left}", "block"),
        ("#t{position:fixed; display:inline-flex}", "flex"),
        ("#t{position:absolute; display:inline-block}", "block"),
        ("#t{position:absolute; display:table-cell}", "block"),
        ("#t{position:absolute; display:contents}", "contents"),
        ("#t{position:sticky}", "inline"),
        ("div{display:flex}", "block"),
        ("div{display:inline-grid} #t{display:inline-table}", "table"),
        ("div{display:block}", "inline"),
    ] {
        check(css, "<div><i id=t>", &[("display", expected)]);
    }
    // One without a box passes on what is around it.
    let css = "div{display:flex} b{display:contents}";
    check(css, "<div><b><i id=t>", &[("display", "block")]);
    check(
        "html{display:contents}",
        "<html id=t>",
        &[("display", "block")],
    );
    let css = "#t{float:left; position:absolute}";
    check(css, "<i id=t>", &[("float", "none")]);
}

#[test]
fn borders_are_whole_pixels() {
    let css = "#t{border:solid; border-width:.4px 1.9px 0 2px}";
    for (ratio, expected) in [(1.0, "1px 1px 0px 2px"), (2.0, "0.5px 1.5px 0px 2px")] {
        assert_eq!(
            show(&style(css, "<p id=t>", ratio), "border-width"),
            expected
        );
    }
}

#[test]
fn percentages_wait_for_layout() {
    let css = "#t{width:calc(50% + 1em); height:min(50%, 40px); margin-left:max(-5%, -10px); \
        min-width:calc(1px - 100%)}";
    let style = style(css, "<p id=t>", 1.0);
    let boxes = &style.computed.boxes;
    let at = |size: &Size, all| match size {
        Size::Length(length) => length.resolve(all),
        _ => f64::NAN,
    };
    assert_eq!(at(&boxes.width, 200.0), 116.0);
    assert_eq!(at(&boxes.height, 200.0), 40.0);
    assert_eq!(at(&boxes.height, 20.0), 10.0);
    assert_eq!(at(&boxes.min_width, 10.0), -9.0);
    let AutoLength::Length(margin) = &boxes.margin_left else {
        panic!("a length");
    };
    assert_eq!(margin.resolve(100.0), -5.0);
    assert_eq!(margin.resolve(1000.0), -10.0);
    assert!(margin.has_percent() && !LengthPercentage::ZERO.has_percent());
}

#[test]
fn lengths_have_an_end() {
    let css = "#t{width:calc(infinity * 1px); font-size:1e30px; order:calc(infinity); \
        margin-left:calc(-infinity * 1px); flex-grow:calc(infinity); height:calc(0 * infinity * 1px)}";
    let expected = [
        ("width", "33554432px"),
        ("font-size", "10000px"),
        ("order", "2147483647"),
        ("margin-left", "-33554432px"),
        ("height", "0px"),
    ];
    check(css, "<p id=t>", &expected);
}

#[test]
fn how_html_looks() {
    for (html, expected) in [
        (
            "<p id=t>",
            &[("display", "block"), ("margin", "16px 0px 16px 0px")][..],
        ),
        (
            "<h1 id=t>",
            &[
                ("font-size", "32px"),
                ("margin-top", "21.44px"),
                ("font-weight", "700"),
            ],
        ),
        ("<b id=t>", &[("display", "inline"), ("font-weight", "700")]),
        ("<a id=t>", &[("color", "rgb(0, 0, 0)")]),
        ("<a id=t href=x>", &[("color", "rgb(0, 0, 238)")]),
        (
            "<ul><li><ul id=t>",
            &[("list-style-type", "circle"), ("margin-top", "0px")],
        ),
        ("<ul id=t dir=rtl>", &[("padding", "0px 40px 0px 0px")]),
        (
            "<ul dir=rtl><li id=t>",
            &[("text-align", "right"), ("display", "list-item")],
        ),
        (
            "<table><tr><td id=t>",
            &[
                ("display", "table-cell"),
                ("vertical-align", "auto middle 0px"),
            ],
        ),
        (
            "<table><tr id=t hidden>",
            &[("display", "table-row"), ("visibility", "collapse")],
        ),
        ("<p id=t hidden>", &[("display", "none")]),
        ("<script id=t></script>", &[("display", "none")]),
        (
            "<pre id=t>",
            &[
                ("white-space", "preserve nowrap"),
                ("font-family", "monospace"),
            ],
        ),
        (
            "<details><summary id=t>",
            &[("list-style", "disclosure-closed inside")],
        ),
        ("<dialog id=t>", &[("display", "none")]),
    ] {
        check("", html, expected);
    }
}

#[test]
fn grids_are_drawn_in_a_shorthand() {
    let css = "#t { --row: 'b b' 2em; grid: [top] 'a .' [mid] [x] var(--row) [end] / 1fr 30% }";
    check(
        css,
        "<p id=t>",
        &[
            ("grid-template-rows", "[top] auto [mid x] 32px [end]"),
            ("grid-template-columns", "1fr 30%"),
            ("grid-template-areas", "\"a .\" \"b b\""),
            ("grid-auto-flow", "row"),
        ],
    );
    check(
        "#t { grid-auto-rows: 1px; grid: auto-flow dense 1em / none }",
        "<p id=t>",
        &[("grid", "none none none 16px auto dense")],
    );
}

#[test]
fn areas_are_rectangles() {
    let areas = |value: &str| {
        let css = format!("#t {{ grid-template-areas: {value} }}");
        show(&style(&css, "<p id=t>", 1.0), "grid-template-areas")
    };
    assert_eq!(areas("'a  a...b' '. . . b'"), "\"a a . b\" \". . . b\"");
    // Not all rows are as long, one area has a corner, and one is in two places.
    assert_eq!(areas("'a' 'b b'"), "none");
    assert_eq!(areas("'a a' 'a b'"), "none");
    assert_eq!(areas("'a . a'"), "none");
    assert_eq!(areas("''"), "none");
}

#[test]
fn an_edge_that_is_left_out_follows_a_name() {
    check(
        "#t { grid-area: a / 2 }",
        "<p id=t>",
        &[("grid-area", "a 2 a auto")],
    );
    check(
        "#t { grid-row: span 2 b; grid-column: 0 }",
        "<p id=t>",
        &[("grid-row", "span 2 b auto"), ("grid-column", "auto auto")],
    );
}
