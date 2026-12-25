//! Flexboxes.

#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::panic, reason = "for tests")]

mod common;

use std::fmt::Write as _;

use common::{Laid, lay_out};

#[track_caller]
fn check(html: &str, expected: &[&str]) {
    let laid = Laid::new(&format!("<body style='margin:0;font-size:0'>{html}"));
    for expected in expected {
        let id = expected.split(':').next().expect("an ID");
        assert_eq!(laid.show(id), *expected);
    }
}

#[test]
fn items_follow_each_other() {
    let items = "<div id=a style='width:100px;height:20px'></div>
        <div id=b style='width:50px;margin-left:10px'></div>";
    let flex = |style: &str| format!("<div style='display:flex;{style}'>{items}</div>");
    // The second is as high as the line.
    check(&flex(""), &["a: 0 0 100 20", "b: 110 0 50 20"]);
    check(
        &flex("flex-direction:row-reverse"),
        &["a: 700 0 100 20", "b: 650 0 50 20"],
    );
    check(
        &flex("direction:rtl"),
        &["a: 700 0 100 20", "b: 650 0 50 20"],
    );
    check(
        &flex("direction:rtl;flex-direction:row-reverse"),
        &["a: 0 0 100 20", "b: 110 0 50 20"],
    );
    check(
        &flex("flex-direction:column;gap:7px"),
        &["a: 0 0 100 20", "b: 10 27 50 0"],
    );
    check(
        &flex("flex-direction:column-reverse;height:60px"),
        &["a: 0 40 100 20", "b: 10 40 50 0"],
    );
    check(&flex("gap:5px 10%"), &["a: 0 0 100 20", "b: 190 0 50 20"]);
}

#[test]
fn free_room_is_shared_out() {
    let flex = |a: &str, b: &str| {
        format!(
            "<div style='display:flex;width:300px'>
             <div id=a style='height:1px;{a}'></div><div id=b style='{b}'></div></div>"
        )
    };
    check(
        &flex("flex:1", "flex:2"),
        &["a: 0 0 100 1", "b: 100 0 200 1"],
    );
    // Less than one takes only a part.
    check(
        &flex("flex-grow:.25", "flex-grow:.25"),
        &["a: 0 0 75 1", "b: 75 0 75 1"],
    );
    // What a limit takes away goes to the others.
    check(
        &flex("flex:1;max-width:40px", "flex:1"),
        &["a: 0 0 40 1", "b: 40 0 260 1"],
    );
    check(
        &flex("flex:1", "flex:1;min-width:200px"),
        &["a: 0 0 100 1", "b: 100 0 200 1"],
    );
    // Large ones shrink more.
    check(
        &flex("width:200px", "width:400px"),
        &["a: 0 0 100 1", "b: 100 0 200 1"],
    );
    check(
        &flex("width:200px;flex-shrink:0", "width:400px"),
        &["a: 0 0 200 1", "b: 200 0 100 1"],
    );
    // Nothing is lost by rounding.
    check(
        "<div style='display:flex;width:100px'><p style='flex:1;height:1px'></p>
         <p style='flex:1'></p><div style='flex:1;height:1px'></div></div>
         <div style='display:flex;width:100px'><i style='flex:1'></i><i style='flex:1'></i>
         <i style='flex:1'></i><b id=a style='width:0;height:1px'></b></div>",
        &["a: 100 1 0 1"],
    );
}

#[test]
fn items_do_not_shrink_below_their_content() {
    let flex = |a: &str| {
        format!(
            "<div style='display:flex;width:100px'><div id=a style='width:90px;{a}'>
             <p style='margin:0;width:60px;height:1px'></p></div>
             <div id=b style='width:200px;flex-shrink:0'></div></div>"
        )
    };
    check(&flex(""), &["a: 0 0 60 1"]);
    check(&flex("min-width:0"), &["a: 0 0 0 1"]);
    check(&flex("overflow:hidden"), &["a: 0 0 0 1"]);
    check(&flex("min-width:70px"), &["a: 0 0 70 1"]);
    // Nor in a column.
    check(
        "<div style='display:flex;flex-direction:column;height:10px'>
         <div id=a style='height:40px'><p style='margin:0;height:30px'></p></div>
         <div id=b style='height:40px;min-height:0'></div></div>",
        &["a: 0 0 800 30", "b: 0 30 800 0"],
    );
    // An image keeps its shape.
    check(
        "<div style='display:flex;width:20px'><img id=a data-size='60 30'></div>
         <div style='display:flex;width:20px'>
         <img id=b data-size='60 30' style='min-width:0;align-self:start'></div>",
        &["a: 0 0 60 30", "b: 0 30 20 10"],
    );
}

#[test]
fn lines_break() {
    let flex = |style: &str| {
        format!(
            "<div id=o style='display:flex;flex-wrap:wrap;width:100px;{style}'>
             <div id=a style='width:60px;height:10px'></div>
             <div id=b style='width:60px;height:20px'></div>
             <div id=c style='width:40px'></div></div>"
        )
    };
    check(
        &flex(""),
        &[
            "o: 0 0 100 30",
            "a: 0 0 60 10",
            "b: 0 10 60 20",
            "c: 60 10 40 20",
        ],
    );
    check(
        &flex("gap:5px"),
        &["o: 0 0 100 40", "b: 0 15 60 20", "c: 0 40 40 0"],
    );
    check(
        &flex("flex-wrap:wrap-reverse"),
        &["a: 0 20 60 10", "b: 0 0 60 20", "c: 60 0 40 20"],
    );
    // The lines share what is left.
    check(
        &flex("height:50px"),
        &["a: 0 0 60 10", "b: 0 20 60 20", "c: 60 20 40 30"],
    );
    check(
        &flex("height:50px;align-content:center"),
        &["a: 0 10 60 10", "b: 0 20 60 20", "c: 60 20 40 20"],
    );
    check(
        &flex("height:50px;align-content:space-between"),
        &["a: 0 0 60 10", "b: 0 30 60 20"],
    );
    check(
        "<div style='display:flex;flex-flow:column wrap;width:100px;height:50px'>
         <div id=a style='height:30px'></div><div id=b style='height:30px'></div></div>",
        &["a: 0 0 50 30", "b: 50 0 50 30"],
    );
}

#[test]
fn items_are_placed_along() {
    let flex = |style: &str| {
        format!(
            "<div style='display:flex;width:100px;{style}'>
             <div id=a style='width:20px;height:1px'></div>
             <div id=b style='width:20px;height:1px'></div></div>"
        )
    };
    let all = [
        ("center", 30, 50),
        ("end", 60, 80),
        ("space-between", 0, 80),
        ("space-around", 15, 65),
        ("space-evenly", 20, 60),
        ("right", 60, 80),
    ];
    for (to, a, b) in all {
        check(
            &flex(&format!("justify-content:{to}")),
            &[&format!("a: {a} 0 20 1"), &format!("b: {b} 0 20 1")],
        );
    }
    // From the other side, only `flex-start` and `flex-end` turn around.
    let reverse = |to| flex(&format!("flex-direction:row-reverse;justify-content:{to}"));
    check(&reverse("flex-end"), &["a: 20 0 20 1", "b: 0 0 20 1"]);
    check(&reverse("end"), &["a: 80 0 20 1", "b: 60 0 20 1"]);
    check(&reverse("left"), &["a: 20 0 20 1", "b: 0 0 20 1"]);
    // Too much sticks out on both sides, unless that is not safe.
    let over = |to| {
        format!(
            "<div style='display:flex;width:10px;justify-content:{to}'>
             <div id=a style='width:30px;flex-shrink:0'></div></div>"
        )
    };
    check(&over("center"), &["a: -10 0 30 0"]);
    check(&over("safe center"), &["a: 0 0 30 0"]);
    check(&over("space-around"), &["a: 0 0 30 0"]);
    // Margins take it all.
    check(
        "<div style='display:flex;width:100px;justify-content:center'>
         <div id=a style='width:20px'></div>
         <div id=b style='width:20px;margin-left:auto'></div></div>",
        &["a: 0 0 20 0", "b: 80 0 20 0"],
    );
}

#[test]
fn items_are_placed_across() {
    check(
        "<div style='display:flex;height:50px'>
         <div id=a style='width:1px;height:10px;align-self:center'></div>
         <div id=b style='width:1px;height:10px;align-self:end'></div>
         <div id=c style='width:1px;height:10px;margin:auto 0'></div>
         <div id=d style='width:1px;height:10px;margin-top:auto'></div>
         <div id=e style='width:1px;max-height:30px'></div>
         <div id=f style='width:1px;align-self:start'></div></div>",
        &[
            "a: 0 20 1 10",
            "b: 1 40 1 10",
            "c: 2 20 1 10",
            "d: 3 40 1 10",
            "e: 4 0 1 30",
            "f: 5 0 1 0",
        ],
    );
    check(
        "<div style='display:flex;flex-direction:column;width:100px'>
         <div id=a style='width:20px;align-self:center'></div>
         <div id=b style='width:20px;align-self:flex-end'></div>
         <div id=c style='align-self:start'></div><div id=d></div>
         <div id=e style='width:20px;margin:0 auto'></div></div>",
        &[
            "a: 40 0 20 0",
            "b: 80 0 20 0",
            "c: 0 0 0 0",
            "d: 0 0 100 0",
            "e: 40 0 20 0",
        ],
    );
    // By the lower edges of what is in them.
    check(
        "<div style='display:flex;align-items:baseline'>
         <div id=a><img data-size='5 30'></div>
         <div id=b style='padding-top:3px'><img data-size='5 10'></div></div>",
        &["a: 0 0 5 30", "b: 5 17 5 13"],
    );
}

#[test]
fn percentages_are_of_a_stretched_height() {
    check(
        "<div style='display:flex;height:80px'>
         <div style='width:10px'><div id=a style='height:50%'></div></div></div>",
        &["a: 0 0 10 40"],
    );
    // In a column, only if the height does not depend on what is in it.
    let column = |style: &str| {
        format!(
            "<div style='display:flex;flex-direction:column;{style}'><div style='flex:1 0 auto'>
             <div id=a style='height:50%'><p style='height:20px;margin:0'></p></div></div></div>"
        )
    };
    check(&column("height:100px"), &["a: 0 0 800 50"]);
    check(&column("min-height:100px"), &["a: 0 0 800 20"]);
}

#[test]
fn what_becomes_an_item() {
    // Text does, white space alone does not, and floats do not float.
    let laid = Laid::new(
        "<body style='margin:0'><div id=o style='display:flex'> <i id=a style='width:10px'></i>
         word <b id=b style='float:right;width:10px'></b> </div>",
    );
    let flexbox = laid.fragment_of("o");
    assert_eq!(flexbox.children.len(), 3);
    let last = flexbox.children.get(2).expect("an item");
    assert!(last.at.x.to_px() < 100.0);
    // `order` changes where they are.
    check(
        "<div style='display:flex'><i id=a style='width:10px;order:1'></i>
         <i id=b style='width:10px'></i><i id=c style='width:10px;order:-1'></i></div>",
        &["a: 20 0 10 0", "b: 10 0 10 0", "c: 0 0 10 0"],
    );
}

#[test]
fn positioned_ones_take_no_part() {
    check(
        "<div style='display:flex;width:100px;height:50px;justify-content:center;
         align-items:end;position:relative'>
         <div id=a style='position:absolute;width:20px;height:10px'></div>
         <div id=b style='width:40px;height:10px'></div>
         <div id=c style='position:absolute;width:20px;height:10px;left:0;top:0'></div>
         <div id=d style='position:relative;left:5px;width:20px;height:10px'></div></div>",
        &[
            "a: 40 40 20 10",
            "b: 20 40 40 10",
            "c: 0 0 20 10",
            "d: 65 40 20 10",
        ],
    );
}

#[test]
fn a_flexbox_is_as_wide_as_its_items() {
    let flex = |style: &str| {
        format!(
            "<div id=o style='float:left;display:flex;gap:5px;{style}'>
             <div style='width:30px'></div><div style='flex:0 0 40px'></div></div>"
        )
    };
    check(&flex(""), &["o: 0 0 75 0"]);
    check(&flex("flex-direction:column"), &["o: 0 0 30 45"]);
    // The second cannot shrink, so that it needs its `flex-basis`.
    check(&flex("width:min-content;flex-wrap:wrap"), &["o: 0 0 40 5"]);
    // In a line of text it stands on its first line.
    check(
        "<img data-size='1 30'><div id=o style='display:inline-flex;flex-direction:column'>
         <img id=a data-size='5 10'><img id=b data-size='5 10'></div>",
        &["a: 1 20 5 10", "b: 1 30 5 10"],
    );
}

#[test]
fn scrolling_goes_the_way_of_the_items() {
    let reach = |style: &str| {
        let laid = Laid::new(&format!(
            "<body style='margin:0'><div id=o style='display:flex;overflow:hidden;width:50px;
             {style}'><div style='flex:0 0 80px;height:10px;margin:0 3px'></div></div>"
        ));
        let reach = laid.fragment_of("o").reach;
        [reach.right.to_px(), reach.left.to_px()]
    };
    assert_eq!(reach(""), [36.0, 0.0]);
    assert_eq!(reach("flex-direction:row-reverse"), [0.0, 36.0]);
}

#[test]
fn flexboxes_inside_each_other_do_not_take_long() {
    for style in [
        "",
        "flex-direction:column",
        "flex-wrap:wrap",
        "flex-flow:column wrap",
        "align-items:baseline",
    ] {
        let mut html = String::from("<body>");
        for _ in 0..200 {
            write!(html, "<div style='display:flex;{style}'>").expect("a string");
        }
        html.push_str("<p>word");
        // One answer for each box takes about 200 steps.
        let result = lay_out(&html, 20_000);
        assert!(result.is_ok(), "{style}");
    }
}

#[test]
fn items_need_what_their_style_says_but_no_less_than_their_content() {
    let row = |flex: &str, item: &str| {
        format!(
            "<div style='width:0'><div id=o style='float:left;display:flex;{flex}'>
             <div style='{item}'><div style='width:50px'></div></div></div>"
        )
    };
    for (flex, item, expected) in [
        ("", "width:80px", "o: 0 0 80 0"),
        ("", "width:20px", "o: 0 0 20 0"),
        // It cannot grow, or shrink, from there.
        ("", "flex:0 1 30px;min-width:0", "o: 0 0 30 0"),
        ("", "flex:0 0 90px", "o: 0 0 90 0"),
        (
            "flex-wrap:wrap",
            "flex:0 1 70px;width:60px;min-width:0",
            "o: 0 0 60 0",
        ),
        ("", "flex:1 1 0;max-width:40px", "o: 0 0 40 0"),
    ] {
        check(&row(flex, item), &[expected]);
    }
}

#[test]
fn a_basis_that_follows_from_the_content_can_be_small() {
    let word = "<i style='float:left;width:50px;height:1px'></i>";
    // The item itself has its ideal width again, if that does not depend on the flexbox.
    for (basis, expected) in [
        ("auto", "o: 0 0 50 1"),
        ("content", "o: 0 0 50 1"),
        ("70%", "o: 0 0 50 2"),
        ("calc(70% - 10.5px)", "o: 0 0 50 2"),
    ] {
        check(
            &format!(
                "<div id=o style='width:min-content;display:flex'>
                 <div style='flex:1 0 {basis}'>{word}{word}</div></div>"
            ),
            &[expected],
        );
    }
}

#[test]
fn a_column_is_as_wide_as_its_lines() {
    check(
        "<div id=o style='float:left;display:flex;flex-flow:column wrap;height:50px;gap:5px'>
         <div id=a style='width:30px;height:30px'></div>
         <div id=b style='width:20px;height:30px'></div>
         <div id=c style='width:40px;height:10px'></div></div>",
        &[
            "o: 0 0 75 50",
            "a: 0 0 30 30",
            "b: 35 0 20 30",
            "c: 35 35 40 10",
        ],
    );
}

#[test]
fn stretch_is_as_high_as_the_line() {
    check(
        "<div style='display:flex;flex-wrap:wrap;width:100px'>
         <div style='width:10px;height:40px'></div>
         <div id=a style='width:10px;height:stretch;margin:5px 0'></div>
         <div id=b style='width:10px;height:10px;min-height:stretch'></div></div>",
        &["a: 10 5 10 30", "b: 20 0 10 40"],
    );
}

#[test]
fn the_baseline_is_that_of_the_item_where_text_begins() {
    // The second item has the baseline, and the flexbox stands on that of the first line.
    let html = |style: &str| {
        format!(
            "<img data-size='1 50'><div style='display:inline-flex;width:20px;{style}'>
             <div id=a style='width:20px;height:10px'></div>
             <div id=b style='width:20px;height:30px'></div></div>"
        )
    };
    check(&html("flex-wrap:wrap"), &["a: 1 40 20 10", "b: 1 50 20 30"]);
    check(
        &html("flex-wrap:wrap-reverse"),
        &["b: 1 20 20 30", "a: 1 50 20 10"],
    );
    check(
        &html("flex-direction:column-reverse"),
        &["b: 1 20 20 30", "a: 1 50 20 10"],
    );
}
