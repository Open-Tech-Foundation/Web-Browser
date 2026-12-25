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

#[test]
fn floating_boxes_stand_beside_each_other() {
    // In rows, below when there is no room, and never above an earlier one.
    check(
        "<body style='margin:0;width:100px'>
         <div id=a style='float:left;width:60px;height:20px'></div>
         <div id=b style='float:right;width:30px;height:40px'></div>
         <div id=c style='float:left;width:50px;height:10px'></div>
         <div id=d style='float:left;width:5px;height:10px'></div>
         <div id=e style='float:left;width:90px;height:10px;margin:1px 2px 3px 4px'></div>
         <div id=f style='height:5px'></div>
         <div id=g style='clear:right;height:5px'></div>
         <div id=h style='clear:both;height:5px;margin-top:9px'></div>",
        &[
            "a: 0 0 60 20",
            "b: 70 0 30 40",
            "c: 0 20 50 10",
            "d: 50 20 5 10",
            "e: 4 41 90 10",
            // Ordinary blocks go behind them.
            "f: 0 0 100 5",
            "g: 0 40 100 5",
            "h: 0 54 100 5",
        ],
    );
}

#[test]
fn floating_boxes_shrink_to_their_content() {
    check(
        "<body style='margin:0'><div id=a style='float:left;padding:1px'>
         <div style='width:30px;height:10px'></div>
         <div style='float:left;width:20px;height:7px'></div>
         <div style='float:left;width:25px;height:7px'></div></div>
         <div style='width:40px'><div id=b style='float:right;clear:left'>
         <div style='float:left;width:30px;height:7px'></div>
         <div style='float:left;width:35px;height:7px'></div></div></div>",
        // The one: 20 and 25 beside each other. The other: no more than there is.
        &["a: 0 0 47 19", "b: 0 19 40 14"],
    );
}

#[test]
fn a_place_that_depends_on_margins_inside() {
    // The margin of the inner block moves both outer ones, and the floating box with them.
    check(
        "<body style='margin:0'><div style='height:10px'></div>
         <div id=a><div id=f style='float:left;width:10px;height:30px'></div>
         <div id=b><div id=c style='margin-top:20px;height:5px'></div></div>
         <div id=d style='overflow:hidden;height:5px'></div></div>",
        &[
            "a: 0 30 800 10",
            "f: 0 30 10 30",
            "c: 0 30 800 5",
            "d: 10 35 790 5",
        ],
    );
    // With `clear` it no longer collapses with what is above the floating box.
    check(
        "<body style='margin:0'><div style='height:10px'></div>
         <div id=a><div id=f style='float:left;width:10px;height:30px'></div>
         <div id=c style='clear:left;margin-top:20px;height:5px'></div></div>",
        &["a: 0 10 800 35", "f: 0 10 10 30", "c: 0 40 800 5"],
    );
}

#[test]
fn independent_blocks_go_beside_floating_ones() {
    check(
        "<body style='margin:0;width:100px'>
         <div style='float:left;width:40px;height:20px'></div>
         <div id=a style='display:flow-root;height:10px'></div>
         <div id=b style='overflow:hidden;width:70px;height:5px;margin:0 auto'></div>
         <img id=c data-size='50 5' style='display:block;margin:0 auto'>",
        // Narrower; too wide, so below; and in the middle of what there is.
        &["a: 40 0 60 10", "b: 15 20 70 5", "c: 25 25 50 5"],
    );
    // Only independent boxes hold floating ones.
    check(
        "<body style='margin:0'><div id=a><div style='float:left;width:9px;height:9px'></div></div>
         <div id=b style='display:flow-root;width:5px'>
         <div style='float:left;width:5px;height:7px;margin-bottom:2px'></div></div>",
        &["a: 0 0 800 0", "b: 9 0 5 9"],
    );
}

#[test]
fn many_floating_boxes_end() {
    // Each is as high as the page, or needs its own row, and is below all others.
    for style in [
        "width:1px;height:9999px",
        "width:60%;height:1px",
        "width:0;height:9px",
    ] {
        let html = format!(
            "<body>{}",
            format!("<p style='float:left;{style}'></p><p>").repeat(4000)
        );
        let start = std::time::Instant::now();
        let _ = lay_out(&html, 1_000_000);
        assert!(
            start.elapsed().as_secs() < 5,
            "{style} took {:?}",
            start.elapsed()
        );
    }
}

#[test]
fn a_height_gives_what_is_in_it_a_width() {
    // The image is as high as the box around it, and that is as wide as the image.
    for style in [
        "float:left",
        "display:inline-block",
        "position:absolute",
        "width:min-content",
    ] {
        check(
            &format!(
                "<body style='margin:0;font-size:0'><div id=a style='height:40px;{style}'>
                 <img id=b data-size='10 5' style='display:block;height:100%'></div>"
            ),
            &["a: 0 0 80 40", "b: 0 0 80 40"],
        );
    }
}

#[test]
fn stretch_leaves_room_for_the_margins_that_stay() {
    let html = |style: &str| {
        format!(
            "<body style='margin:0'><div style='height:100px;{style}'>
             <div id=a style='height:stretch;margin:10px 0'></div></div>"
        )
    };
    check(&html("display:flow-root"), &["a: 0 10 800 80"]);
    check(&html("padding-top:1px"), &["a: 0 11 800 90"]);
    check(&html(""), &["a: 0 10 800 100"]);
}

#[test]
fn an_image_keeps_its_ratio_within_limits() {
    let html = |style: &str| {
        format!(
            "<body style='margin:0'><img id=a data-size='10 10' style='display:block;
             aspect-ratio:2;box-sizing:border-box;padding:20px 5px;{style}'>"
        )
    };
    // It is not lower than its padding, and gets its width from that.
    check(&html(""), &["a: 0 0 80 40"]);
    check(&html("max-height:20px"), &["a: 0 0 80 40"]);
    check(&html("max-width:55px"), &["a: 0 0 55 40"]);
}

#[test]
fn units_follow_the_font() {
    // `0` is 572 of 1000 units wide in Noto Sans, and `x` is 536 high.
    check(
        "<body style='margin:0;font:100px/1 x'><div id=a style='width:1ch;height:1ex'>",
        &["a: 0 0 57.203125 53.59375"],
    );
}

#[test]
fn clipped_on_one_side_only() {
    // `clip` stays beside `hidden`, and it lets the box be as narrow as its style says.
    let laid = Laid::new(
        "<body style='margin:0;font-size:0'><div style='display:flex;width:10px'>
         <div id=a style='overflow:clip hidden'><img data-size='30 5'></div>
         <div id=b style='overflow:hidden clip'><img data-size='30 5'></div>",
    );
    assert_eq!(laid.show("a"), "a: 0 0 30 5");
    assert_eq!(laid.show("b"), "b: 30 0 0 5");
}

#[test]
fn blocks_are_justified() {
    // The box around it is 200 wide, and what is in it 50 by 10.
    for (around, own, expected) in [
        ("", "", "a: 0 0 200 10"),
        ("", "justify-self:center", "a: 75 0 50 10"),
        ("", "justify-self:end;margin-right:10px", "a: 140 0 50 10"),
        ("", "justify-self:stretch", "a: 0 0 200 10"),
        ("", "justify-self:end;width:300px", "a: -100 0 300 10"),
        ("", "justify-self:safe end;width:300px", "a: 0 0 300 10"),
        ("", "justify-self:baseline", "a: 0 0 50 10"),
        ("", "justify-self:last baseline", "a: 150 0 50 10"),
        // Margins that are `auto` come first.
        (
            "",
            "justify-self:end;margin-left:auto;margin-right:auto",
            "a: 75 0 50 10",
        ),
        ("", "justify-self:center;float:left", "a: 0 0 50 10"),
        ("direction:rtl", "justify-self:end", "a: 0 0 50 10"),
        (
            "direction:rtl",
            "justify-self:safe center;width:300px",
            "a: -100 0 300 10",
        ),
        (
            "direction:rtl",
            "justify-self:self-start;direction:ltr",
            "a: 0 0 50 10",
        ),
        ("justify-items:center", "", "a: 75 0 50 10"),
        (
            "justify-items:center",
            "justify-self:right",
            "a: 150 0 50 10",
        ),
        (
            "justify-items:center",
            "justify-self:normal",
            "a: 0 0 200 10",
        ),
        ("justify-items:center", "display:flex", "a: 75 0 50 10"),
        ("justify-items:center", "display:table", "a: 75 0 50 10"),
        ("", "display:table;justify-self:stretch", "a: 0 0 200 10"),
    ] {
        let html = format!(
            "<body style='margin:0'><div style='width:200px;{around}'><div id=a style='{own}'>\
             <div style='width:50px;height:10px'></div></div></div>"
        );
        check(&html, &[expected]);
    }
}

#[test]
fn justified_blocks_and_what_is_around_them() {
    // Those in an inline box are not aligned by what is around that.
    check(
        "<body style='margin:0'><div style='width:200px;justify-items:end'><span>\
         <div id=a style='width:50px;height:10px'></div>\
         <div id=b style='width:50px;height:10px;justify-self:center'></div></span></div>",
        &["a: 0 0 50 10", "b: 75 10 50 10"],
    );
    // Floating boxes only matter for one that they do not reach into, and what floats in
    // the other goes with it.
    check(
        "<body style='margin:0'><div style='width:200px;justify-items:center'>\
         <div style='float:left;width:40px;height:50px'></div>\
         <div id=a style='width:50px;height:10px'></div>\
         <div id=b style='width:50px;height:10px;overflow:hidden'></div>\
         <div><div id=c style='float:left;width:60px;height:10px'></div></div></div>",
        &["a: 75 0 50 10", "b: 95 10 50 10", "c: 70 20 60 10"],
    );
}
