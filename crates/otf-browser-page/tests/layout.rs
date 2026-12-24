//! Where the boxes of a page go, from HTML to positions.

#![forbid(unsafe_code)]

mod common;

use common::{Laid, lay_out};

/// Checks `id: x y width height`, positions being those in the page.
#[track_caller]
fn check(html: &str, expected: &[&str]) {
    let laid = Laid::new(html);
    for line in expected {
        let id = line.split(':').next().unwrap_or_default();
        assert_eq!(laid.show(id), *line, "in {html}");
    }
}

#[test]
fn widths_fill_and_margins_centre() {
    check(
        "<body style='margin:0'><div id=a style='height:10px'></div>
         <div id=b style='width:50%;height:10px;margin:0 auto'></div>
         <div id=c style='width:100px;height:10px;margin-left:auto'></div>
         <div id=d style='margin:0 10px 0 20px;height:10px;padding:1px;border:2px solid'></div>
         <div id=e style='width:900px;height:10px;margin:0 auto'></div>
         <div id=f style='width:100px;height:10px;padding:5px;box-sizing:border-box'></div>",
        &[
            "a: 0 0 800 10",
            "b: 200 10 400 10",
            "c: 700 20 100 10",
            "d: 20 30 770 16",
            "e: 0 46 900 10",
            "f: 0 56 100 10",
        ],
    );
}

#[test]
fn right_to_left_starts_at_the_right() {
    check(
        "<body dir=rtl style='margin:0'><div id=a style='width:100px;height:10px'></div>
         <div id=b style='width:100px;height:10px;margin:0 7px 0 3px'></div>
         <div id=c style='width:900px;height:10px'></div>
         <div dir=ltr style='width:300px'><p id=d style='width:10px;margin:0'></div>",
        &[
            "a: 700 0 100 10",
            "b: 693 10 100 10",
            "c: -100 20 900 10",
            "d: 500 30 10 0",
        ],
    );
}

#[test]
fn margins_collapse() {
    // Between blocks, with the parent's, and through empty ones.
    check(
        "<body style='margin:8px'><div id=a style='margin:20px 0'>
         <div id=b style='margin:30px 0;height:10px'></div>
         <div id=c style='margin:5px 0 40px;height:10px'></div></div>
         <div id=d style='margin:15px 0'></div>
         <div id=e style='height:10px;margin-top:-10px'></div>",
        &[
            "body: 8 30 784 90",
            "a: 8 30 784 50",
            "b: 8 30 784 10",
            "c: 8 70 784 10",
            "d: 8 120 784 0",
            "e: 8 110 784 10",
        ],
    );
}

#[test]
fn what_keeps_margins_in() {
    let page = |style: &str| {
        format!(
            "<body style='margin:0'><div id=a style='{style}'><div id=b \
             style='margin:10px 0;height:10px'></div></div><div id=c style='height:10px'></div>"
        )
    };
    for (style, expected) in [
        ("", ["a: 0 10 800 10", "b: 0 10 800 10", "c: 0 30 800 10"]),
        (
            "padding-top:1px",
            ["a: 0 0 800 21", "b: 0 11 800 10", "c: 0 31 800 10"],
        ),
        (
            "border-bottom:1px solid",
            ["a: 0 10 800 21", "b: 0 10 800 10", "c: 0 31 800 10"],
        ),
        (
            "overflow:hidden",
            ["a: 0 0 800 30", "b: 0 10 800 10", "c: 0 30 800 10"],
        ),
        (
            "display:flow-root",
            ["a: 0 0 800 30", "b: 0 10 800 10", "c: 0 30 800 10"],
        ),
        (
            "overflow:clip",
            ["a: 0 10 800 10", "b: 0 10 800 10", "c: 0 30 800 10"],
        ),
        // A height of its own keeps the last margin in, but not the first.
        (
            "height:15px",
            ["a: 0 10 800 15", "b: 0 10 800 10", "c: 0 25 800 10"],
        ),
        (
            "min-height:15px",
            ["a: 0 10 800 15", "b: 0 10 800 10", "c: 0 25 800 10"],
        ),
        (
            "min-height:5px",
            ["a: 0 10 800 10", "b: 0 10 800 10", "c: 0 30 800 10"],
        ),
    ] {
        check(&page(style), &expected);
    }
}

#[test]
fn heights() {
    check(
        "<html style='height:100%'><body style='margin:0;height:100%'>
         <div id=a style='height:50%'><div id=b style='height:50%'></div></div>
         <div id=c><div id=d style='height:50%'></div></div>
         <div id=e style='height:100px;max-height:50px;min-height:60px'></div>
         <div id=f style='height:calc(10% + 10px);box-sizing:border-box;padding-top:80px'></div>
         <div id=g style='min-height:10%'></div>",
        &[
            "body: 0 0 800 600",
            "a: 0 0 800 300",
            "b: 0 0 800 150",
            "d: 0 300 800 0",
            "e: 0 300 800 60",
            "f: 0 360 800 80",
            "g: 0 440 800 60",
        ],
    );
}

#[test]
fn sizes_from_the_content() {
    let inner = "<div style='width:120px;height:10px;margin-left:5px'></div>
        <div style='width:50%;padding-left:30px'></div>";
    for (style, width) in [
        ("width:min-content", 125),
        ("width:max-content", 125),
        ("width:fit-content", 125),
        ("width:fit-content;max-width:100px", 100),
        ("width:10px;min-width:min-content", 125),
        ("width:min-content;padding:0 10px", 145),
        (
            "width:min-content;padding:0 10px;box-sizing:border-box",
            145,
        ),
        ("max-width:max-content", 125),
        ("width:stretch;margin:0 10px", 780),
    ] {
        let html = format!("<body style='margin:0'><div id=a style='{style}'>{inner}</div>");
        assert_eq!(Laid::new(&html).size("a").0, f64::from(width), "{style}");
    }
}

#[test]
fn ratios() {
    for (style, expected) in [
        ("width:100px;aspect-ratio:2", (100.0, 50.0)),
        ("height:100px;aspect-ratio:2", (200.0, 100.0)),
        ("width:100px;aspect-ratio:2;padding:10px", (120.0, 70.0)),
        (
            "width:100px;aspect-ratio:2;padding:10px;box-sizing:border-box",
            (100.0, 50.0),
        ),
        // Content that is higher wins, unless it can be scrolled to.
        ("width:20px;aspect-ratio:1", (20.0, 30.0)),
        ("width:20px;aspect-ratio:1;overflow:hidden", (20.0, 20.0)),
        ("width:20px;aspect-ratio:1;min-height:0", (20.0, 20.0)),
        ("width:100px;aspect-ratio:1;max-height:40px", (100.0, 40.0)),
        ("width:100px;height:10px;aspect-ratio:1", (100.0, 10.0)),
        ("width:100px;aspect-ratio:0/1", (100.0, 30.0)),
    ] {
        let html = format!(
            "<body style='margin:0'><div id=a style='{style}'><div style='height:30px'></div></div>"
        );
        assert_eq!(Laid::new(&html).size("a"), expected, "{style}");
    }
}

#[test]
fn images_keep_their_ratio() {
    for (size, style, expected) in [
        ("200 100", "", (200.0, 100.0)),
        ("200 100", "width:50px", (50.0, 25.0)),
        ("200 100", "height:50px", (100.0, 50.0)),
        ("200 100", "max-width:100px", (100.0, 50.0)),
        ("200 100", "min-height:200px", (400.0, 200.0)),
        ("200 100", "max-width:100px;max-height:20px", (40.0, 20.0)),
        ("200 100", "max-width:100px;min-height:80px", (100.0, 80.0)),
        (
            "200 100",
            "width:50%;padding:10px;box-sizing:border-box",
            (400.0, 210.0),
        ),
        ("200 100", "width:50px;aspect-ratio:1", (50.0, 50.0)),
        ("200 100", "width:50px;aspect-ratio:auto 1", (50.0, 25.0)),
        ("- -", "", (300.0, 150.0)),
        ("- 50", "", (300.0, 50.0)),
        ("200 100", "width:min-content;height:7px", (14.0, 7.0)),
    ] {
        let html = format!(
            "<body style='margin:0'><img id=a data-size='{size}' style='display:block;{style}'>"
        );
        assert_eq!(Laid::new(&html).size("a"), expected, "{size}, {style}");
    }
}

#[test]
fn boxes_around_lines() {
    // Text beside blocks gets a block of its own; white space alone does not.
    let laid = Laid::new(
        "<body><div id=a> <p></p> text <b>bold<div>block</div></b><i> </i> <p></p></div>
         <div id=b><!-- --> <span></span></div><div id=c style='white-space:pre'> <p></p></div>",
    );
    assert_eq!(laid.children("a"), ["p", "", "div", "p"]);
    assert_eq!(laid.children("b"), [""; 0]);
    assert_eq!(laid.children("c"), ["", "p"]);
}

#[test]
fn deep_and_large_pages_stop() {
    use otf_browser_layout::LimitReached;
    // As deep as the parser lets it be.
    let deep = |depth: usize| format!("<body>{}", "<div>".repeat(depth));
    assert!(lay_out(&deep(1000), 10_000).is_ok());
    assert_eq!(lay_out(&deep(500), 400).err(), Some(LimitReached::Work));
    let wide = format!("<body>{}", "<p></p>".repeat(20_000));
    assert!(lay_out(&wide, 50_000).is_ok());
    // Each level asks for the width of what is in it, but only once.
    let nested = "<div style='width:fit-content;min-width:min-content;margin:1px'>".repeat(500);
    assert!(lay_out(&format!("<body>{nested}"), 5_000).is_ok());
}
