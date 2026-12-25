//! Boxes with a `position`, and how far what is in a box reaches.

#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::panic, reason = "for tests")]

mod common;

use common::{Laid, lay_out};
use otf_browser_layout::LimitReached;

#[track_caller]
fn check(html: &str, expected: &[&str]) {
    let laid = Laid::new(html);
    for expected in expected {
        let id = expected.split(':').next().expect("an ID");
        assert_eq!(laid.show(id), *expected);
    }
}

/// How far what is in a box sticks out: above, to the right, below and to the left.
fn reach(laid: &Laid, id: &str) -> [f64; 4] {
    let reach = laid.fragment_of(id).reach;
    [reach.top, reach.right, reach.bottom, reach.left].map(|side| side.to_px())
}

#[test]
fn relative_ones_move_alone() {
    check(
        "<body style='margin:0'>
         <div id=a style='position:relative;left:10px;top:5px;height:20px'>
         <div id=b style='position:relative;right:3px;bottom:1px;height:4px'></div></div>
         <div id=c style='height:1px'></div>
         <div id=d style='position:relative;left:1px;right:9px;direction:rtl;height:1px'></div>
         <div style='direction:rtl'>
         <div id=e style='position:relative;left:1px;right:9px;height:1px'></div></div>",
        &[
            "a: 10 5 800 20",
            "b: 7 4 800 4",
            "c: 0 20 800 1",
            // The box around it says which side wins.
            "d: 1 21 800 1",
            "e: -9 22 800 1",
        ],
    );
    // A percentage of a height that is not known is no number.
    check(
        "<body style='margin:0'><div><div id=a style='position:relative;top:50%'></div></div>
         <div style='height:40px'><div id=b style='position:relative;top:50%'></div></div>",
        &["a: 0 0 800 0", "b: 0 20 800 0"],
    );
}

#[test]
fn inline_ones_move_all_that_is_in_them() {
    check(
        "<body style='margin:0;font-size:0'>
         <span style='position:relative;left:10px;top:5px'><img id=a data-size='20 10'>
         <u style='position:relative;left:1px'><img id=b data-size='20 10'>
         <p id=c style='margin:0;height:7px'></p></u>
         <i id=d style='float:right;width:9px;height:9px'></i></span>
         <img id=e data-size='20 10'>",
        &[
            "a: 10 5 20 10",
            "b: 31 5 20 10",
            "c: 11 15 800 7",
            "d: 801 22 9 9",
            "e: 0 17 20 10",
        ],
    );
}

#[test]
fn absolute_ones_refer_to_the_box_with_a_position() {
    check(
        "<body style='margin:0'><div style='height:10px'></div>
         <div style='position:relative;width:200px;height:100px;border:5px solid;padding:20px'>
         <div style='overflow:hidden'>
         <p id=a style='position:absolute;left:0;top:0;width:50%;height:50%;margin:0'></p>
         <p id=b style='position:absolute;right:10%;bottom:1px;width:30px;height:9px;margin:2px'>
         </p></div></div>
         <p id=c style='position:absolute;right:0;bottom:0;width:30px;height:9px;margin:0'></p>",
        &["a: 5 15 120 70", "b: 189 143 30 9", "c: 770 591 30 9"],
    );
    // What is in one that is absolute itself refers to that, also if it comes later.
    check(
        "<body style='margin:0'><div style='position:absolute;left:100px;top:50px;width:80px'>
         <div style='height:30px'><p id=a style='position:absolute;inset:0;margin:0'></p></div>
         <div style='height:30px'></div></div>",
        &["a: 100 50 80 60"],
    );
}

#[test]
fn absolute_ones_stay_where_they_would_be() {
    check(
        "<body style='margin:0'><p style='margin:0 0 20px;height:10px'></p>
         <div style='margin-left:7px'>
         <p id=a style='position:absolute;width:5px;height:5px;margin:1px'></p></div>
         <p id=b style='height:10px'></p>",
        // It has no effect on the margins, or on what follows.
        &["a: 8 31 5 5", "b: 0 30 800 10"],
    );
    check(
        "<body style='margin:0;font-size:0'><img data-size='20 10'>
         <u id=a style='position:absolute;width:5px;height:5px'></u>
         <p id=b style='position:absolute;width:5px;height:5px;margin:0'></p>
         <img id=c data-size='20 10'>",
        // In the line, or below what is in it so far.
        &["a: 20 0 5 5", "b: 0 10 5 5", "c: 20 0 20 10"],
    );
    // The margin at the end of the inline box comes after it.
    check(
        "<body style='margin:0;font-size:0'><span style='margin:0 9px 0 3px'>
         <img data-size='20 10'><u id=a style='position:absolute;width:5px;height:5px'></u></span>
         <u id=b style='position:absolute;width:5px;height:5px'></u><img data-size='1 1'>",
        &["a: 23 0 5 5", "b: 32 0 5 5"],
    );
}

#[test]
fn insets_give_the_size() {
    let page = |style: &str| {
        format!(
            "<body style='margin:0'>
             <div style='position:relative;width:200px;height:100px'>
             <div id=a style='position:absolute;{style}'>
             <div style='width:30px;height:15px'></div></div></div>"
        )
    };
    for (style, expected) in [
        ("left:0", "a: 0 0 30 15"),
        ("inset:10px", "a: 10 10 180 80"),
        (
            "inset:10px;max-height:20px;max-width:50%",
            "a: 10 10 100 20",
        ),
        (
            "inset:10px;margin:auto;width:50px;height:20px",
            "a: 75 40 50 20",
        ),
        ("inset:10px;margin-left:auto;width:50px", "a: 140 10 50 80"),
        // Too wide: it begins where text does.
        (
            "inset:0;margin:auto;width:300px;height:10px",
            "a: 0 45 300 10",
        ),
        ("inset:0;width:50px;height:min-content", "a: 0 0 50 15"),
        ("top:0;bottom:0;aspect-ratio:2/1", "a: 0 0 200 100"),
        ("inset:10px;aspect-ratio:2/1", "a: 10 10 180 90"),
        (
            "inset:10px;padding:5px;box-sizing:border-box",
            "a: 10 10 180 80",
        ),
    ] {
        assert_eq!(Laid::new(&page(style)).show("a"), expected, "{style}");
    }
    check(
        "<body style='margin:0;direction:rtl'>
         <div style='position:relative;width:200px;height:100px'>
         <div id=a style='position:absolute;left:0;right:0;width:50px'></div>
         <div id=b style='position:absolute;width:50px'></div>
         <img id=c style='position:absolute;inset:0;margin:auto' data-size='20 10'></div>",
        &["a: 750 0 50 0", "b: 750 0 50 0", "c: 690 45 20 10"],
    );
}

#[test]
fn fixed_ones_refer_to_the_window() {
    check(
        "<body style='margin:0'>
         <div style='position:relative;margin:50px;width:200px;height:100px;overflow:hidden'>
         <p id=a style='position:fixed;right:0;bottom:0;width:10%;height:10%;margin:0'></p>
         <p id=b style='position:fixed;width:9px;height:9px;margin:0'></p>
         <div style='position:absolute;inset:20px'>
         <p id=c style='position:fixed;top:0;width:9px;height:9px;margin:0'></p></div></div>",
        &["a: 720 540 80 60", "b: 50 50 9 9", "c: 70 0 9 9"],
    );
}

#[test]
fn an_inline_box_can_be_what_they_refer_to() {
    check(
        "<body style='margin:0;font-size:0'><img data-size='20 10'>
         <span style='position:relative;padding:0 3px;border:solid;border-width:0 2px'>
         <img data-size='30 10'>
         <u id=a style='position:absolute;left:0;width:5px;height:5px'></u>
         <u id=b style='position:absolute;right:0;width:5px;height:5px'></u></span>",
        &["a: 22 0 5 5", "b: 53 0 5 5"],
    );
}

#[test]
fn tells_how_far_to_scroll() {
    let laid = Laid::new(
        "<body style='margin:0'>
         <div id=a style='width:100px;height:50px;padding:10px;overflow:auto;border:1px solid'>
         <div id=b style='width:150px;height:80px;margin:5px'></div></div>
         <div id=c style='position:relative;width:100px;height:50px;overflow:auto'>
         <div id=d style='height:10px'>
         <p style='position:absolute;left:-30px;top:-20px;width:200px;height:90px;margin:0'></p>
         </div></div>
         <div id=e style='width:100px;height:50px'><div style='height:70px;overflow:hidden'>
         <p style='width:900px;height:900px'></p></div></div>",
    );
    // With the margin of what is in it, and its own padding at the end.
    assert_eq!(reach(&laid, "a"), [0.0, 60.0, 40.0, 0.0]);
    assert_eq!(reach(&laid, "c"), [20.0, 70.0, 20.0, 30.0]);
    // It belongs to the box that it refers to.
    assert_eq!(reach(&laid, "d"), [0.0; 4]);
    // What a box hides does not count outside.
    assert_eq!(reach(&laid, "e"), [0.0, 0.0, 20.0, 0.0]);

    // The content ends there also if it has no width, but a box that is not in it counts
    // only if it has an area.
    for (style, down) in [("", 40.0), ("float:left", 40.0), ("position:absolute", 0.0)] {
        let laid = Laid::new(&format!(
            "<div id=a style='position:relative;width:100px;height:50px;overflow:auto'>
             <div style='width:0;height:90px;{style}'></div></div>"
        ));
        assert_eq!(reach(&laid, "a"), [0.0, 0.0, down, 0.0], "{style}");
    }

    // The page can be scrolled to the end of what is in it, but a fixed box stays.
    let laid = Laid::new(
        "<html style='overflow:hidden'><body style='margin:0'><p style='height:700px;margin:0'></p>
         <p style='position:fixed;top:0;left:900px;width:9px;height:9px;margin:0'></p>
         <p style='position:absolute;top:0;left:790px;width:20px;height:9px;margin:0'></p>",
    );
    let reach = laid.fragment.reach;
    assert_eq!((reach.right.to_px(), reach.bottom.to_px()), (10.0, 100.0));
}

#[test]
fn many_of_them_end() {
    let deep = |tag: &str, style: &str, inside: &str| {
        let open = format!("<{tag} style='{style}'>").repeat(250);
        format!("<body>{open}{}", inside.repeat(20_000))
    };
    for html in [
        // Each goes up through all the boxes around it.
        deep("div", "", "<p style='position:absolute'></p>"),
        // Each is moved by all of them.
        deep("span", "position:relative;left:1px", "<img>"),
        deep(
            "span",
            "position:relative",
            "<u style='position:absolute'></u>",
        ),
        // Each refers to the one before.
        deep(
            "div",
            "position:absolute;inset:1px",
            "<p style='position:fixed'></p>",
        ),
    ] {
        let start = std::time::Instant::now();
        match lay_out(&html, 1_000_000) {
            Ok(_) | Err(LimitReached::Work) => {}
            Err(other) => panic!("{other}"),
        }
        let took = start.elapsed();
        assert!(
            took.as_secs() < 5,
            "{} took {took:?}",
            html.get(..60).unwrap_or("")
        );
    }
}

/// A box of 100 by 100 with one of some size in it.
fn aligned(style: &str, size: &str) -> String {
    format!(
        "<body style='margin:0'><div style='position:relative;width:100px;height:100px;{style}'>
         <div id=a style='position:absolute;{size}'><div style='width:20px;height:10px'>"
    )
}

#[test]
fn they_are_aligned_between_their_insets() {
    let inset = "inset:10px 30px 20px 10px";
    for (style, expected) in [
        ("", "a: 10 10 60 70"),
        ("justify-self:center", "a: 30 10 20 70"),
        ("place-self:end", "a: 50 70 20 10"),
        ("place-self:last baseline", "a: 50 70 20 10"),
        ("place-self:start;margin:5px", "a: 15 15 20 10"),
        ("justify-self:right;direction:rtl", "a: 50 10 20 70"),
        ("justify-self:self-start;direction:rtl", "a: 50 10 20 70"),
        ("align-self:stretch;aspect-ratio:1", "a: 10 10 70 70"),
        ("align-self:center;aspect-ratio:2", "a: 10 30 60 30"),
        // Margins that are `auto` win.
        ("place-self:end;margin:auto", "a: 30 40 20 10"),
        // With only one inset there is nothing to align in.
        ("justify-self:center;right:auto", "a: 10 10 20 70"),
    ] {
        check(&aligned("", &format!("{inset};{style}")), &[expected]);
    }
}

#[test]
fn aligned_ones_that_are_too_large_stay_in_what_they_refer_to() {
    for (around, style, expected) in [
        ("", "width:80px;justify-self:center", "a: 15 0 80 10"),
        ("", "width:95px;justify-self:center", "a: 5 0 95 10"),
        ("", "width:120px;justify-self:end", "a: 0 0 120 10"),
        ("", "width:120px;justify-self:unsafe end", "a: -30 0 120 10"),
        (
            "direction:rtl",
            "width:120px;justify-self:end",
            "a: -20 0 120 10",
        ),
        // What can be scrolled to is not limited.
        (
            "overflow:auto",
            "width:120px;justify-self:start",
            "a: 20 0 120 10",
        ),
    ] {
        let html = aligned(around, &format!("inset:0 10px auto 20px;{style}"));
        check(&html, &[expected]);
    }
}

#[test]
fn insets_that_leave_no_room_give_way() {
    // The one where text ends does.
    check(&aligned("", "inset:70px"), &["a: 70 70 0 0"]);
    check(&aligned("direction:rtl", "inset:70px"), &["a: 30 70 0 0"]);
    check(
        &aligned("", "inset:70px;width:10px;height:10px;margin:auto"),
        &["a: 70 65 10 10"],
    );
}

#[test]
fn without_insets_they_are_aligned_where_they_would_be() {
    for (around, style, expected) in [
        ("", "justify-self:center", "a: 40 0 20 10"),
        ("justify-items:end", "", "a: 80 0 20 10"),
        ("direction:rtl", "justify-self:end", "a: 0 0 20 10"),
        // There is no height to align in.
        ("", "align-self:center", "a: 0 -5 20 10"),
        // In a line there is no width either.
        (
            "text-indent:30px",
            "display:inline;justify-self:end",
            "a: 10 0 20 10",
        ),
    ] {
        check(&aligned(around, style), &[expected]);
    }
}

#[test]
fn stretch_is_what_the_margins_leave() {
    check(
        &aligned("", "top:10px;bottom:20px;height:stretch;margin:5px 0"),
        &["a: 0 15 20 60"],
    );
}

#[test]
fn beside_text_of_the_other_direction_they_go_where_that_ends() {
    // Latin letters in a block that goes to the left: they still go to the right.
    let letters = |html: &str| {
        let laid = Laid::new(&format!(
            "<body style='margin:0;direction:rtl'><span id=b>word</span>{html}"
        ));
        let x = |id| {
            let show = laid.show(id);
            show.split(' ')
                .nth(1)
                .expect("a place")
                .parse::<f64>()
                .expect("a number")
        };
        (x("a"), x("b") + laid.size("b").0)
    };
    let a = "<i id=a style='position:absolute;width:9px;height:9px'></i>";
    let (at, end) = letters(&format!("{a}word"));
    assert_eq!(at, end);
    let (at, end) = letters(&format!("<b style='padding-right:7px'></b>{a}word"));
    assert_eq!(at, end + 7.0);
    // At the end of the line it is where the block goes.
    let (at, end) = letters(a);
    assert_eq!(end, 800.0);
    assert!(at < 800.0 - 9.0 - 20.0, "{at}");
}

#[test]
fn after_a_full_line_they_go_to_the_next() {
    let place = |direction: &str, width: u32, after: &str| {
        let laid = Laid::new(&format!(
            "<body style='margin:0'><div style='direction:{direction};font-size:0;width:{width}px'>
             <img data-size='20 10'><img data-size='20 10'><u id=a
             style='position:absolute;width:5px;height:5px'></u>{after}</div>"
        ));
        laid.show("a")
    };
    let img = "<img data-size='20 10'>";
    assert_eq!(place("ltr", 40, img), "a: 40 0 5 5");
    assert_eq!(place("ltr", 15, img), "a: 0 20 5 5");
    assert_eq!(place("ltr", 15, ""), "a: 0 20 5 5");
    assert_eq!(place("rtl", 15, img), "a: 10 20 5 5");
    assert_eq!(place("rtl", 15, ""), "a: 10 20 5 5");
}

#[test]
fn floating_ones_count_with_their_margins_only_among_blocks() {
    let bottom = |before: &str, style: &str| {
        let laid = Laid::new(&format!(
            "<body style='margin:0;font-size:0'>
             <div id=o style='overflow:hidden;height:10px;padding-bottom:7px'>{before}
             <p style='float:left;margin:0;{style}'></p></div>"
        ));
        reach(&laid, "o")[2]
    };
    let img = "<img data-size='5 5'>";
    for (style, among_blocks, in_a_line, in_a_block) in [
        ("width:1px;height:40px", 30.0, 23.0, 23.0),
        ("width:0;height:40px", 30.0, 0.0, 0.0),
        ("width:1px;height:20px;margin-bottom:9px", 19.0, 3.0, 3.0),
    ] {
        assert_eq!(bottom("", style), among_blocks, "{style}");
        assert_eq!(bottom(img, style), in_a_line, "{style}");
        assert_eq!(bottom("<div>", style), in_a_block, "{style}");
    }
}

#[test]
fn text_moves_once_with_the_box_it_is_in() {
    let text_at = |html: &str| {
        let laid = Laid::new(&format!("<body style='margin:0'>{html}"));
        let mut rest = vec![(0.0, std::sync::Arc::clone(&laid.fragment))];
        let mut found = Vec::new();
        while let Some((x, fragment)) = rest.pop() {
            if fragment.text.is_some() {
                found.push(x);
            }
            let children = fragment.children.iter();
            rest.extend(children.map(|c| (x + c.at.x.to_px(), std::sync::Arc::clone(&c.fragment))));
        }
        found
    };
    let moved = "position:relative;left:50px";
    for html in [
        format!("<div style='{moved}'>a</div>"),
        format!("<div style='{moved}'>a<p></p></div>"),
        format!("<div style='{moved};display:grid'>a</div>"),
        format!("<b style='{moved}'>a</b>"),
        format!("<b style='{moved}'><div>a</div></b>"),
        format!("<b style='{moved}'><div style='display:flex'>a</div></b>"),
        format!("<div style='{moved};display:table-cell'>a</div>"),
    ] {
        assert_eq!(text_at(&html), [50.0], "{html}");
    }
}
