//! What a page looks like, by the colours of some of its pixels.

#![forbid(unsafe_code)]
#![allow(clippy::expect_used, reason = "for tests")]

mod common;

use std::time::{Duration, Instant};

use common::{Laid, fonts, lay_out_document, styles};
use otf_2d_engine_cpu::{CpuRenderer, PixelFormat, Pixmap, RenderParams};
use otf_2d_engine_scene::Scene;
use otf_browser_dom::NodeData;
use otf_browser_layout::Length;
use otf_browser_page::{canvas, parse_document};
use otf_browser_paint::{PaintError, Source, View, paint};

const RED: [u8; 3] = [255, 0, 0];
const LIME: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255, 255, 255];
const BLACK: [u8; 3] = [0, 0, 0];

/// Boxes without a colour of their own, so that tests are short.
const CSS: &str = "<!DOCTYPE html><style>body{margin:0;font-size:0}
    .r{background:red}.g{background:lime}.b{background:blue}
    .s{width:40px;height:40px}.a{position:absolute}</style>";

fn view() -> View {
    View {
        x: Length::ZERO,
        y: Length::ZERO,
        width: 200,
        height: 200,
        scale: 1.0,
    }
}

fn scene(laid: &Laid, view: &View) -> Result<Scene, PaintError> {
    let styles = styles(&laid.document);
    let canvas = canvas(&laid.document, |node| styles.get(&node));
    let source = Source {
        boxes: laid.layout.boxes(),
        page: &laid.fragment,
        canvas: canvas.and_then(|node| laid.layout.boxes().of(node)),
        fonts: &|style, number| fonts().face(style, number),
    };
    paint(&source, view)
}

fn pixels(html: &str, view: &View) -> Pixmap {
    let laid = Laid::new(&format!("{CSS}{html}"));
    let scene = scene(&laid, view).expect("a scene");
    let files = fonts().files();
    let mut params = RenderParams::new(view.width, view.height);
    params.fonts = Some(&files);
    let mut pixels = Pixmap::new(view.width, view.height, PixelFormat::Rgba8Premul);
    CpuRenderer::new()
        .render(&scene, &mut pixels.as_target(), &params)
        .expect("a picture");
    pixels
}

fn color(pixels: &Pixmap, x: u32, y: u32) -> [u8; 3] {
    let [r, g, b, _] = pixels.pixel(x, y).expect("a pixel in the picture");
    [r, g, b]
}

#[track_caller]
fn check(html: &str, expected: &[(u32, u32, [u8; 3])]) {
    let pixels = pixels(html, &view());
    for &(x, y, expected) in expected {
        assert_eq!(color(&pixels, x, y), expected, "at {x} {y} of {html}");
    }
}

#[test]
fn a_background_ends_with_its_borders() {
    check(
        "<div class='r s' style='margin:10px;border:5px solid blue'>",
        &[
            (9, 30, WHITE),
            (10, 30, BLUE),
            (14, 30, BLUE),
            (15, 30, RED),
            (54, 30, RED),
            (55, 30, BLUE),
            (59, 30, BLUE),
            (60, 30, WHITE),
        ],
    );
}

#[test]
fn the_page_has_the_background_of_the_root_or_the_body() {
    check(
        "<body class=g><div class='r s'>",
        &[(10, 10, RED), (199, 199, LIME)],
    );
    check(
        "<style>html{background:blue}</style><body class=g><div class='r s'>",
        &[(10, 10, RED), (100, 10, LIME), (199, 199, BLUE)],
    );
}

#[test]
fn a_background_of_none_takes_the_color_away() {
    check(
        "<div class='r s' style='background:none'></div><div class=s style='background:none red'>",
        &[(10, 10, WHITE), (10, 50, RED)],
    );
    // What is not supported leaves what was there.
    check(
        "<div class='r s' style='background:none none'></div>",
        &[(10, 10, RED)],
    );
    check(
        "<div class='r s' style='background:url(x) lime'></div>",
        &[(10, 10, RED)],
    );
}

#[test]
fn stacks_are_in_the_order_of_the_standard() {
    // From the back: below zero, blocks, floats, lines, then those with a position.
    check(
        "<div class='g s'></div><div class='a s r' style='top:0;left:20px;z-index:-1'></div>",
        &[(30, 10, LIME), (50, 10, RED)],
    );
    check(
        "<div class='r s' style='float:left'></div><div class='g s' style='width:80px'></div>",
        &[(10, 10, RED), (60, 10, LIME)],
    );
    check(
        "<div style='height:0'><span class='b s' style='display:inline-block'></span></div>
         <div class='r s' style='float:left;margin-left:20px'></div>",
        &[(30, 10, BLUE), (50, 10, RED)],
    );
    // An index counts among all in the same stack, however deep they are.
    check(
        "<div class='a'><div class='a s r' style='z-index:2'></div></div>
         <div class='a s g' style='left:20px;z-index:1'></div>",
        &[(30, 10, RED), (50, 10, LIME)],
    );
    // But not out of a stack that has an index.
    check(
        "<div class='a' style='z-index:0'><div class='a s r' style='z-index:2'></div></div>
         <div class='a s g' style='left:20px;z-index:1'></div>",
        &[(30, 10, LIME)],
    );
    // One that is fixed is placed by the window, and yet in the stack where it stands.
    check(
        "<div class='a' style='z-index:1'>
         <div class='s r' style='position:fixed;top:0;left:0;z-index:9'></div></div>
         <div class='a s g' style='left:20px;z-index:2'></div>",
        &[(10, 10, RED), (30, 10, LIME)],
    );
    // The order of the document, and not that of the boxes that say where they are.
    check(
        "<div class='a s r' style='top:0;left:0'></div>
         <div class='s g' style='position:relative;left:20px'></div>",
        &[(30, 10, LIME)],
    );
}

#[test]
fn items_have_an_index_without_a_position() {
    let page = |first: &str, second: &str| {
        format!(
            "<div style='display:flex'><div class='r s' style='{first}'></div>
             <div class='g s' style='margin-left:-20px;{second}'></div></div>"
        )
    };
    check(&page("", ""), &[(30, 10, LIME)]);
    check(&page("z-index:1", ""), &[(30, 10, RED)]);
    // The first one has moved behind the other, which now begins outside of the window.
    check(&page("order:1", ""), &[(10, 10, LIME), (30, 10, RED)]);
}

#[test]
fn what_is_in_an_inline_box_is_in_its_stack() {
    let page = |style: &str| {
        format!(
            "<span style='position:relative;{style}'>
             <span class='r s' style='display:inline-block'></span></span>
             <div class='a s g' style='top:0;left:20px;z-index:1'></div>"
        )
    };
    check(&page(""), &[(30, 10, LIME)]);
    check(&page("z-index:2"), &[(30, 10, RED)]);
}

#[test]
fn overflow_cuts_what_is_inside() {
    let page = |outer: &str, inner: &str| {
        format!(
            "<div class='s' style='border:5px solid blue;{outer}'>
             <div class='g' style='width:100px;height:100px;{inner}'></div></div>"
        )
    };
    check(&page("", ""), &[(47, 20, LIME), (90, 20, LIME)]);
    check(
        &page("overflow:hidden", ""),
        &[(44, 20, LIME), (45, 20, BLUE), (60, 20, WHITE)],
    );
    // One that is placed by a box further out is not cut.
    check(
        &page("overflow:hidden", "position:absolute"),
        &[(90, 20, LIME)],
    );
    check(
        &page("overflow:hidden;position:relative", "position:absolute"),
        &[(90, 20, WHITE)],
    );
    // `clip` can cut one direction alone.
    check(
        &page("overflow-x:clip", ""),
        &[(60, 20, WHITE), (20, 90, LIME)],
    );
    // Borders and text are cut as well.
    check(
        "<div class=s style='overflow:hidden'>
         <div style='width:100px;height:9px;border:3px solid red'></div></div>",
        &[(39, 1, RED), (40, 1, WHITE)],
    );
}

#[test]
fn hidden_boxes_keep_what_is_visible_in_them() {
    check(
        "<div class='r s' style='visibility:hidden'>
         <div class=g style='visibility:visible;width:10px;height:10px'></div></div>",
        &[(5, 5, LIME), (20, 20, WHITE)],
    );
    let table = "<table style='border-spacing:0'><td class=r style='padding:20px;empty-cells:";
    check(&format!("{table}show'>"), &[(10, 10, RED)]);
    check(&format!("{table}hide'>"), &[(10, 10, WHITE)]);
}

#[test]
fn cells_have_the_backgrounds_of_what_they_begin_in() {
    let cell = "padding:10px";
    let page = |start: &str, rows: &str| {
        format!("<table {start} style='border-spacing:10px;background:blue'>{rows}")
    };
    // Cells of 20 pixels, at 10, 40 and 70. The second goes on in the next row.
    let rows = format!(
        "<tr class=r><td style='{cell}'><td rowspan=2 style='{cell}'><td class=g style='{cell}'>
         <tr><td style='{cell}'>"
    );
    check(
        &page("", &rows),
        &[
            (20, 20, RED),
            (35, 20, BLUE),
            (50, 20, RED),
            (50, 35, RED),
            (50, 50, RED),
            (80, 20, LIME),
            (20, 50, BLUE),
        ],
    );
    // A group is below its rows, and a column below both.
    let rows = format!(
        "<colgroup class=r><col><col class=g></colgroup>
         <tr><td style='{cell}'><td style='{cell}'>
         <tbody class=b style='background:white'><tr><td style='{cell}'>
         <tr class=r><td style='{cell}'>"
    );
    check(
        &page("", &rows),
        &[
            (20, 20, RED),
            (50, 20, LIME),
            (35, 20, BLUE),
            (20, 50, WHITE),
            (20, 65, BLUE),
            (20, 80, RED),
        ],
    );
    // In a table from right to left, the first column is on the right.
    let rows = format!(
        "<col class=g><col><tr><td style='{cell}'><td style='{cell}'>
         <tr><td colspan=2 style='{cell}'>"
    );
    check(
        &page(
            "dir=rtl",
            &format!("{rows}</table><style>table{{margin:0 auto 0 0}}</style>"),
        ),
        &[
            (50, 20, LIME),
            (20, 20, BLUE),
            (20, 50, LIME),
            (50, 50, LIME),
        ],
    );
    // Nothing of the row is behind a cell that is not drawn.
    check(
        &page(
            "",
            &format!("<tr class=r><td style='{cell};empty-cells:hide'><td style='{cell}'>"),
        ),
        &[(20, 20, BLUE), (50, 20, RED)],
    );
}

#[test]
fn borders_have_their_styles() {
    let page = |style: &str| format!("<div class=s style='border:{style}'>");
    check(
        &page("9px double red"),
        &[(1, 20, RED), (4, 20, WHITE), (7, 20, RED)],
    );
    check(&page("9px hidden red"), &[(4, 20, WHITE)]);
    // The sides meet at the corners.
    check(
        &page("20px solid;border-color:red lime blue black"),
        &[(12, 5, RED), (5, 12, BLACK), (75, 12, LIME), (12, 75, BLUE)],
    );
    // A dash at each end, and gaps between.
    let dashed = pixels(&page("10px dashed red"), &view());
    let row: Vec<bool> = (0..60).map(|x| color(&dashed, x, 5) == RED).collect();
    assert!(row.first() == Some(&true) && row.last() == Some(&true) && row.contains(&false));
    let dotted = pixels(&page("10px dotted red"), &view());
    assert_eq!((color(&dotted, 5, 5), color(&dotted, 0, 0)), (RED, WHITE));
    let dark = color(&pixels(&page("10px inset red"), &view()), 30, 5);
    assert!(dark[0] > 0 && dark[0] < 255 && dark[1] == 0, "{dark:?}");
    check(&page("10px inset red"), &[(30, 55, RED)]);
}

#[test]
fn an_inline_box_has_borders_only_where_it_ends() {
    let page = |direction: &str| {
        format!(
            "<div style='width:60px;direction:{direction}'>
             <span style='font-size:20px;border:solid red;border-width:0 5px'>
             <img data-size='50 20'><img data-size='40 20'></span></div>"
        )
    };
    let red = |pixels: &Pixmap, y: u32| -> Vec<u32> {
        (0..200).filter(|x| color(pixels, *x, y) == RED).collect()
    };
    // The left one is on the first line, and the right one on the second.
    let laid = pixels(&page("ltr"), &view());
    assert_eq!(red(&laid, 15), [0, 1, 2, 3, 4]);
    assert_eq!(red(&laid, 42), [40, 41, 42, 43, 44]);
    let laid = pixels(&page("rtl"), &view());
    assert_eq!(red(&laid, 15), [55, 56, 57, 58, 59]);
    assert_eq!(red(&laid, 42), [15, 16, 17, 18, 19]);
}

#[test]
fn text_has_its_color_and_place() {
    let html = "<p style='margin:0;font:40px/60px x;color:blue'>HHHH";
    let blue = |pixels: &Pixmap, rows: std::ops::Range<u32>| {
        let all = rows.flat_map(|y| (0..200).map(move |x| (x, y)));
        all.filter(|&(x, y)| color(pixels, x, y) == BLUE).count()
    };
    let whole = pixels(html, &view());
    assert_eq!(blue(&whole, 0..10), 0);
    assert!(blue(&whole, 10..50) > 400);
    assert_eq!(blue(&whole, 60..200), 0);
    // A part of the page, twice as large.
    let part = View {
        y: Length::from_px(30.0),
        scale: 2.0,
        ..view()
    };
    let part = pixels(html, &part);
    assert!(blue(&part, 0..20) > 400);
    assert_eq!(blue(&part, 60..200), 0);
    // Without a font for them, letters of another are not drawn instead.
    let clear = pixels("<p style='font-size:40px;color:transparent'>HHHH", &view());
    assert_eq!(blue(&clear, 0..200), 0);
}

#[test]
fn boxes_that_touch_leave_no_line() {
    let third = View {
        scale: 1.3,
        ..view()
    };
    let html = "<div class=r style='height:10.3px'></div>".repeat(12);
    let pixels = pixels(&html, &third);
    assert!((0..150).all(|y| color(&pixels, 50, y) == RED));
}

#[test]
fn deep_and_wide_pages_are_drawn_in_time() {
    let start = Instant::now();
    // Deeper than a stack of calls would bear, each one cut and in a stack of its own.
    let html = format!("{CSS}<div class=r style='position:relative;z-index:0;overflow:hidden'>");
    let mut document = parse_document(&html).expect("a page");
    let is_div = |data: Option<&NodeData>| matches!(data, Some(NodeData::Element(element)) if element.is_html("div"));
    let mut nodes = document.descendants(document.root()).map(|(node, _)| node);
    let mut last = nodes
        .find(|node| is_div(document.data(*node)))
        .expect("a div");
    let data = document.data(last).cloned().expect("a div");
    for _ in 0..4000 {
        let node = document.create(data.clone()).expect("few nodes");
        document.append(node, last).expect("a place");
        last = node;
    }
    let laid = lay_out_document(document, 1_000_000).expect("within the budget");
    scene(&laid, &view()).expect("a scene");
    // Dashes are only made where they are seen.
    let html = format!("{CSS}<div style='height:30000000px;border:1px dotted red'>");
    let laid = Laid::new(&html);
    let far = View {
        y: Length::from_px(20_000_000.0),
        ..view()
    };
    scene(&laid, &far).expect("a scene");
    assert!(start.elapsed() < Duration::from_secs(20));
    // There is an end to how much there can be.
    let wide = View {
        width: 20_000_000,
        ..view()
    };
    let laid = Laid::new(&format!(
        "{CSS}<div style='width:20000000px;border-top:1px dotted red'>"
    ));
    assert_eq!(scene(&laid, &wide).err(), Some(PaintError::TooMany));
}
