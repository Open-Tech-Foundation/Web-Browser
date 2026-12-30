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

const PURPLE: [u8; 3] = [128, 0, 128];

/// The same, but each part of a colour can be this much off.
fn check_near(html: &str, near: u8, expected: &[(u32, u32, [u8; 3])]) {
    let pixels = pixels(html, &view());
    for (x, y, wanted) in expected {
        let found = color(&pixels, *x, *y);
        let is_near = found
            .iter()
            .zip(wanted)
            .all(|(a, b)| a.abs_diff(*b) <= near);
        assert!(is_near, "{html} at {x}, {y}: {found:?}, not {wanted:?}");
    }
}

#[test]
fn gradients_go_from_color_to_color() {
    let page = |image: &str| format!("<div style='width:100px;height:100px;background:{image}'>");
    let near = |image: &str, expected: &[(u32, u32, [u8; 3])]| {
        check_near(&page(image), 4, expected);
    };
    near(
        "linear-gradient(red,blue)",
        &[(50, 0, RED), (50, 50, PURPLE), (50, 99, BLUE)],
    );
    near(
        "linear-gradient(90deg,red,blue)",
        &[(0, 9, RED), (99, 9, BLUE)],
    );
    // The other two corners have the middle colour.
    let corners = [
        (0, 99, RED),
        (99, 0, BLUE),
        (1, 1, PURPLE),
        (98, 98, PURPLE),
    ];
    near("linear-gradient(to top right,red,blue)", &corners);
    // What is clear is mixed by how much it covers, so nothing gets dark.
    near(
        "linear-gradient(90deg,transparent,red)",
        &[(50, 50, [255, 127, 127])],
    );
    // A colour with two places, and one that comes at once.
    near(
        "linear-gradient(90deg,red 0 30px,lime 30px 60px,blue 0)",
        &[(29, 5, RED), (31, 5, LIME), (59, 5, LIME), (61, 5, BLUE)],
    );
    // Half of the change is at the hint.
    near("linear-gradient(90deg,red,20%,blue)", &[(20, 5, PURPLE)]);
    near(
        "repeating-linear-gradient(90deg,red 0 10px,lime 10px 20px)",
        &[(5, 5, RED), (15, 5, LIME), (25, 5, RED), (95, 5, LIME)],
    );
    near("linear-gradient(lime)", &[(5, 5, LIME), (95, 95, LIME)]);
}

#[test]
fn radial_gradients_go_to_sides_and_corners() {
    let page = |image: &str| format!("<div style='width:100px;height:50px;background:{image}'>");
    let check = |image: &str, expected: &[(u32, u32, [u8; 3])]| {
        check_near(&page(image), 6, expected);
    };
    let hard = "red 50%,blue 50%";
    let sides = [(26, 25, RED), (23, 25, BLUE), (50, 14, RED), (50, 11, BLUE)];
    check(&format!("radial-gradient(closest-side,{hard})"), &sides);
    let circle = [(39, 25, RED), (35, 25, BLUE), (50, 14, RED), (50, 11, BLUE)];
    check(
        &format!("radial-gradient(circle closest-side,{hard})"),
        &circle,
    );
    let place = [(10, 10, RED), (17, 10, RED), (23, 10, BLUE)];
    check(
        &format!("radial-gradient(20px at 10px 10px,{hard})"),
        &place,
    );
    // It begins within the colours, and begins again.
    let again = "repeating-radial-gradient(circle at 0 25px,red 5px 15px,lime 15px 25px)";
    check(
        again,
        &[(2, 25, LIME), (10, 25, RED), (20, 25, LIME), (30, 25, RED)],
    );
    check("radial-gradient(0px at 9px 9px,red,blue)", &[(9, 9, BLUE)]);
}

#[test]
fn background_images_have_places_and_sizes() {
    let page = |style: &str| {
        let image = "linear-gradient(red,red)";
        format!("<div style='width:100px;height:100px;background:{image} {style}'>")
    };
    let check = |style: &str, expected: &[(u32, u32, [u8; 3])]| check(&page(style), expected);
    check(
        "10px 20px/30px 40px no-repeat lime",
        &[
            (9, 30, LIME),
            (10, 20, RED),
            (39, 59, RED),
            (40, 59, LIME),
            (39, 60, LIME),
        ],
    );
    check(
        "right 10px bottom/20px 20px no-repeat",
        &[
            (69, 90, WHITE),
            (70, 90, RED),
            (89, 99, RED),
            (90, 99, WHITE),
        ],
    );
    let middle = [
        (39, 50, WHITE),
        (40, 40, RED),
        (59, 59, RED),
        (60, 50, WHITE),
    ];
    check("center/20px 20px no-repeat", &middle);
    check("0 0/20px 20px repeat-x", &[(99, 19, RED), (99, 20, WHITE)]);
    // Three fit, with 10 pixels to share.
    let space = [
        (29, 5, RED),
        (32, 5, WHITE),
        (36, 5, RED),
        (66, 5, WHITE),
        (99, 5, RED),
    ];
    check("0 0/30px 30px space", &space);
}

#[test]
fn many_small_images_are_as_right_as_few() {
    let html = "<div style='width:100px;height:100px;background:
        linear-gradient(90deg,red 50%,lime 50%) 1px 0/4px 4px'>";
    let expected = [
        (1, 9, RED),
        (2, 9, RED),
        (3, 9, LIME),
        (4, 9, LIME),
        (97, 99, RED),
        (100, 9, WHITE),
    ];
    check(html, &expected);
}

#[test]
fn backgrounds_are_cut_and_placed_by_their_boxes() {
    let page = |style: &str| {
        format!(
            "<div style='width:60px;height:60px;padding:10px;border:10px solid transparent;
            background:linear-gradient(red,red) no-repeat {style}'>"
        )
    };
    check(
        &page(""),
        &[
            (9, 50, WHITE),
            (10, 50, RED),
            (89, 50, RED),
            (90, 50, WHITE),
        ],
    );
    let content = [
        (19, 50, WHITE),
        (20, 50, RED),
        (79, 50, RED),
        (80, 50, WHITE),
    ];
    check(&page("content-box"), &content);
    let both = [(0, 50, BLUE), (19, 50, BLUE), (20, 50, RED)];
    check(&page("content-box border-box blue"), &both);
}

#[test]
fn the_page_has_the_images_of_the_body() {
    let html = "<style>body{height:50px;background:linear-gradient(red 50%,blue 50%)}</style>";
    check(
        html,
        &[
            (5, 24, RED),
            (5, 26, BLUE),
            (199, 60, RED),
            (199, 199, BLUE),
        ],
    );
    let fixed =
        "<style>body{height:900px;background:linear-gradient(red 50%,blue 50%) fixed}</style>";
    check(fixed, &[(5, 99, RED), (5, 101, BLUE)]);
}

#[test]
fn corners_are_round() {
    let page = |style: &str| format!("<div class=r style='width:100px;height:60px;{style}'>");
    let round = [
        (1, 1, WHITE),
        (10, 10, RED),
        (98, 1, WHITE),
        (50, 0, RED),
        (0, 30, RED),
    ];
    check(&page("border-radius:20px"), &round);
    // Too much for the sides, so that it is less at all corners.
    let pill = [(3, 5, WHITE), (31, 1, RED), (1, 30, RED), (97, 54, WHITE)];
    check(&page("border-radius:999px"), &pill);
    let ellipse = [(12, 6, WHITE), (50, 1, RED), (1, 30, RED), (16, 11, RED)];
    check(&page("border-radius:50%"), &ellipse);
    let one = [(1, 1, WHITE), (98, 1, RED), (98, 58, RED), (1, 58, RED)];
    check(&page("border-top-left-radius:20px"), &one);
    let start = "direction:rtl;border-start-start-radius:20px";
    check(&page(start), &[(1, 1, RED), (98, 1, WHITE)]);
}

#[test]
fn round_borders_have_the_colors_of_their_sides() {
    let html = "<div style='width:80px;height:80px;background:lime;border:10px solid;
        border-radius:30px;border-color:red blue black blue'>";
    let sides = [(50, 5, RED), (95, 50, BLUE), (50, 95, BLACK), (5, 50, BLUE)];
    check(html, &sides);
    // The corners belong to both sides, up to the line between them.
    check(
        html,
        &[
            (1, 1, WHITE),
            (13, 9, RED),
            (9, 13, BLUE),
            (50, 50, LIME),
            (18, 18, LIME),
        ],
    );
    let thin = "<div class=g style='width:100px;height:100px;border-radius:30px;border-top:20px solid red'>";
    check(
        thin,
        &[(50, 19, RED), (50, 21, LIME), (1, 60, LIME), (1, 1, WHITE)],
    );
}

#[test]
fn round_corners_cut_what_is_inside() {
    let page = |inside: &str| {
        format!(
            "<div style='width:80px;height:80px;border:10px solid blue;border-radius:40px;
            overflow:hidden'>{inside}</div>"
        )
    };
    let red = "<div class=r style='height:80px'></div>";
    // At 19, 19 there is only the border, whose inside is round too.
    let expected = [
        (12, 50, RED),
        (50, 12, RED),
        (16, 16, BLUE),
        (4, 4, WHITE),
        (24, 24, RED),
    ];
    check(&page(red), &expected);
    // One in another, each with its own.
    let inner = "<div style='width:40px;height:40px;border-radius:20px;overflow:hidden;
        position:relative;left:20px;top:20px'><div class=r style='height:40px'></div></div>";
    check(
        &page(inner),
        &[(33, 33, WHITE), (50, 50, RED), (37, 37, RED)],
    );
}

#[test]
fn shadows_are_below_and_inset_ones_above() {
    let page = |style: &str| {
        format!(
            "<div class=g style='width:60px;height:60px;position:absolute;top:20px;left:20px;{style}'>"
        )
    };
    let sharp = [
        (15, 50, WHITE),
        (50, 50, LIME),
        (85, 50, RED),
        (50, 85, RED),
        (91, 50, WHITE),
    ];
    // 2D-Engine makes even a sharp edge a little soft.
    let check = |html: &str, expected: &[(u32, u32, [u8; 3])]| check_near(html, 12, expected);
    check(&page("box-shadow:10px 10px red"), &sharp);
    let spread = [
        (16, 50, RED),
        (14, 50, WHITE),
        (84, 50, RED),
        (86, 50, WHITE),
    ];
    check(&page("box-shadow:0 0 0 5px red"), &spread);
    // The first one is on top.
    let two = [(18, 50, RED), (12, 50, BLUE)];
    check(&page("box-shadow:0 0 0 5px red,0 0 0 10px blue"), &two);
    let inset = [(22, 50, BLUE), (26, 50, LIME), (19, 50, WHITE)];
    check(&page("box-shadow:inset 0 0 0 5px blue"), &inset);
    // It is not seen through the box.
    let clear = "background:none;box-shadow:10px 0 red";
    check(&page(clear), &[(50, 50, WHITE), (85, 50, RED)]);
    check_near(
        &page("box-shadow:0 0 20px black"),
        12,
        &[(19, 50, [131; 3])],
    );
}

#[test]
fn what_has_an_opacity_is_mixed_as_one() {
    let half = |inside: &str| format!("<div class='s r' style='opacity:.5'>{inside}</div>");
    let red = [255, 128, 128];
    let blue = [128, 128, 255];
    // The blue box does not let the red one through.
    let inner = "<div class=b style='width:20px;height:20px'></div>";
    check_near(
        &half(inner),
        1,
        &[(30, 30, red), (10, 10, blue), (60, 10, WHITE)],
    );
    let twice = half("<div class=b style='width:20px;height:20px;opacity:.5'></div>");
    check_near(&twice, 1, &[(10, 10, [191, 128, 191]), (30, 30, red)]);
    check(
        "<div class='s r' style='opacity:0'><p class=s>",
        &[(10, 10, WHITE)],
    );
    // It makes a stack: what is in it does not go above what comes later.
    let html = "<div style='opacity:.99'><div class='s a r' style='z-index:9'></div></div>
        <div class='s a g' style='z-index:1'></div>";
    check(html, &[(10, 10, LIME)]);
    // One without a position is drawn as if it had one.
    let later = "<div class='s r' style='opacity:.999'></div><div class='s g' style='margin-top:-40px'></div>";
    check_near(later, 1, &[(10, 10, RED)]);
}

#[test]
fn a_row_has_one_image_for_all_its_cells() {
    let html = "<table style='border-spacing:0'><tr style='background:
        linear-gradient(90deg,red 50%,blue 50%)'><td style='width:40px;height:20px;padding:0'>
        <td style='width:40px;padding:0'></table>";
    check(
        html,
        &[(5, 5, RED), (38, 5, RED), (42, 5, BLUE), (78, 5, BLUE)],
    );
}

#[test]
fn a_page_that_is_covered_too_often_is_not_drawn() {
    let page = |background: &str, count: usize| {
        let one = "<p style='position:absolute;inset:0;margin:0;background:";
        Laid::new(&format!(
            "{CSS}{}",
            format!("{one}{background}'></p>").repeat(count)
        ))
    };
    let gradient = "linear-gradient(red,blue)";
    assert!(scene(&page(gradient, 50), &view()).is_ok());
    let error = scene(&page(gradient, 101), &view()).err();
    assert_eq!(error, Some(PaintError::TooMany));
    assert!(scene(&page("red", 101), &view()).is_ok());
}

#[test]
fn many_effects_end_in_time() {
    let many = |one: &str, count: usize| one.repeat(count);
    let pages = [
        many("<div style='opacity:.5'>", 1000),
        many("<div style='opacity:.5'>a</div>", 20_000),
        many(
            "<div style='overflow:hidden;border-radius:9px;height:99px;padding:1px'>a",
            1000,
        ),
        many(
            "<p style='border-radius:9px;overflow:hidden;height:9px;margin:-9px'>a</p>",
            20_000,
        ),
        many(
            "<p style='box-shadow:0 0 90px red;height:9px;margin:-9px'></p>",
            5_000,
        ),
        format!(
            "<p style='box-shadow:{}0 0 red'>",
            many("0 0 99px red,", 20_000)
        ),
        format!(
            "<p style='height:99px;background:{}red'>",
            many("linear-gradient(red,blue),", 5_000)
        ),
        format!(
            "<p style='height:99px;background:linear-gradient({}red)'>",
            many("red,", 100_000)
        ),
        "<p style='height:9000px;background:linear-gradient(red,blue) 0 0/.01px .01px'>".to_owned(),
        "<p style='height:1e9px;background:linear-gradient(red,blue) 0 0/1px 1e9px'>".to_owned(),
        "<p style='height:1e9px;border:1px dotted;border-radius:9px'>".to_owned(),
        "<p style='height:1e9px;border-radius:1e9px;box-shadow:0 0 1e9px 1e9px red'>".to_owned(),
        "<p style='height:9px;background:radial-gradient(1e-9px 1e9px,red,blue)'>".to_owned(),
        "<p style='height:9px;background:repeating-linear-gradient(red 0,blue 1e-9px)'>".to_owned(),
    ];
    for html in pages {
        let laid = Laid::new(&format!("{CSS}{html}"));
        let start = Instant::now();
        let result = scene(&laid, &view());
        let made = start.elapsed();
        if let Ok(scene) = &result {
            let files = fonts().files();
            let mut params = RenderParams::new(200, 200);
            params.fonts = Some(&files);
            let mut pixels = Pixmap::new(200, 200, PixelFormat::Rgba8Premul);
            let drawn = CpuRenderer::new().render(scene, &mut pixels.as_target(), &params);
            drawn.expect("a picture");
        }
        let took = start.elapsed();
        let name = html.get(..70).unwrap_or(&html);
        println!("{took:?} ({made:?}), {}: {name}", result.is_ok());
        assert!(took < Duration::from_secs(20), "{name} took {took:?}");
    }
}
