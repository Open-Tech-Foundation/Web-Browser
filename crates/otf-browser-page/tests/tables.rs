//! Tables.

#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::panic, reason = "for tests")]

mod common;

use common::{Laid, lay_out};

#[track_caller]
fn check(html: &str, expected: &[&str]) {
    let laid = Laid::new(&format!(
        "<style>table{{border-spacing:0}}td{{padding:0}}i{{display:block;width:30px;height:10px}}\
         </style><body style='margin:0;font-size:0'>{html}"
    ));
    for expected in expected {
        let id = expected.split(':').next().expect("an ID");
        assert_eq!(laid.show(id), *expected);
    }
}

#[test]
fn cells_share_rows_and_columns() {
    check(
        "<table id=t style='border-spacing:5px 3px;border:1px solid;padding:2px'>\
         <tr id=r><td id=a><i></i><td id=b><i></i><i></i>\
         <tr><td id=c><i style='width:50px'></i><td id=d></table>",
        &[
            "t: 0 0 101 45",
            "r: 8 6 85 20",
            "a: 8 6 50 20",
            "b: 63 6 30 20",
            "c: 8 29 50 10",
            "d: 63 29 30 10",
        ],
    );
    check(
        "<table id=t style='direction:rtl;width:100px'><tr><td id=a style='width:20px'><td id=b></table>",
        &["a: 80 0 20 0", "b: 0 0 80 0"],
    );
}

#[test]
fn cells_can_take_several_columns_and_rows() {
    check(
        "<table id=t><tr><td id=a colspan=2><i style='width:80px'></i><td id=b rowspan=2><i></i>\
         <tr><td id=c><i></i><td id=d><i style='width:10px'></i></table>",
        &[
            "t: 0 0 110 20",
            "a: 0 0 80 10",
            "b: 80 0 30 20",
            "c: 0 10 60 10",
            "d: 60 10 20 10",
        ],
    );
    // No rows are all of the group, and no cell goes on in another group.
    check(
        "<table><tbody><tr><td id=a rowspan=0><i></i><td><i></i><tr><td><i></i>\
         <tbody><tr><td id=b rowspan=9><i></i></table>",
        &["a: 0 0 30 20", "b: 0 20 30 10"],
    );
    // What is not a number does not count.
    check(
        "<table><tr><td id=a colspan=x><i></i><td id=b colspan=-2><i></i><td id=c></table>",
        &["a: 0 0 30 10", "b: 30 0 30 10", "c: 60 0 0 10"],
    );
}

#[test]
fn heads_and_feet_go_to_the_ends() {
    check(
        "<table><tfoot id=f><tr><td><i></i><tbody id=b><tr><td><i></i>\
         <thead id=h><tr><td><i></i></table>",
        &["h: 0 0 30 10", "b: 0 10 30 10", "f: 0 20 30 10"],
    );
}

#[test]
fn missing_parts_are_added() {
    check(
        "<div style='display:table-cell' id=a><i></i></div> \
         <div style='display:table-cell' id=b><i></i></div><i id=c></i>",
        &["a: 0 0 30 10", "b: 30 0 30 10", "c: 0 10 30 10"],
    );
    check(
        "<div style='display:table' id=t><i id=a></i><div id=r style='display:table-row'>\
         <i id=b></i></div></div>",
        &[
            "t: 0 0 30 20",
            "a: 0 0 30 10",
            "r: 0 10 30 10",
            "b: 0 10 30 10",
        ],
    );
    // In a line it is a table in the line.
    check(
        "<span><b style='display:table-cell' id=a><i></i></b></span><img id=b data-size='7 10'>",
        &["a: 0 0 30 10", "b: 30 0 7 10"],
    );
}

#[test]
fn columns_have_widths() {
    check(
        "<table style='width:200px'><col style='width:20%'><col style='width:50px'>\
         <tr><td id=a><td id=b><td id=c></table>",
        &["a: 0 0 40 0", "b: 40 0 50 0", "c: 90 0 110 0"],
    );
    // What is in the cells does not matter here.
    check(
        "<table style='width:100px;table-layout:fixed'>\
         <tr><td id=a style='width:20px'><i></i><td id=b><tr><td><i style='width:90px'></i></table>",
        &["a: 0 0 20 10", "b: 20 0 80 10"],
    );
    // A table is never narrower than what is in it.
    check(
        "<table id=t style='width:10px'><tr><td><i></i></table>",
        &["t: 0 0 30 10"],
    );
    // It gets as wide as percentages of it need.
    check(
        "<table id=t><tr><td id=a style='width:10%'><i></i><td id=b></table>",
        &["t: 0 0 300 10", "a: 0 0 30 10"],
    );
}

#[test]
fn rows_have_heights() {
    check(
        "<table style='height:100px'><tr id=a><td><i></i>\
         <tr id=b style='height:20%'><td><tr id=c style='height:5px'><td><i></i></table>",
        &["a: 0 0 30 70", "b: 0 70 30 20", "c: 0 90 30 10"],
    );
    // Rows get higher by how high they are.
    check(
        "<table><tbody style='height:80px'><tr id=a><td><i></i>\
         <tr id=b><td><i></i><i></i><i></i></table>",
        &["a: 0 0 30 20", "b: 0 20 30 60"],
    );
    // A percentage is of the height that the cell has at the end.
    check(
        "<table style='height:60px'><tr><td><i id=a style='height:50%'></i></table>",
        &["a: 0 15 30 30"],
    );
}

#[test]
fn cells_are_aligned() {
    check(
        "<table><tr><td><i style='height:40px'></i>\
         <td style='vertical-align:top'><i id=a></i><td><i id=b></i>\
         <td style='vertical-align:bottom'><i id=c></i></table>",
        &["a: 30 0 30 10", "b: 60 15 30 10", "c: 90 30 30 10"],
    );
    check(
        "<table><tr style='vertical-align:baseline'><td><i id=a style='height:40px'></i>\
         <td><i id=b></i><i></i></table>",
        &["a: 0 0 30 40", "b: 30 20 30 10"],
    );
}

#[test]
fn borders_can_be_shared() {
    check(
        "<table id=t style='border-collapse:collapse;border:6px solid'>\
         <tr><td id=a style='border:2px solid'><i></i>\
         <td id=b style='border:10px solid'><i></i></table>",
        &["t: 0 0 86 30", "a: 3 5 38 20", "b: 41 5 40 20"],
    );
}

#[test]
fn captions_are_outside_the_borders() {
    let html = "<table id=t style='border:5px solid;margin:0 auto'>\
        <caption id=a><i style='width:60px'></i></caption>\
        <caption id=b style='caption-side:bottom;margin:3px'><i></i></caption>\
        <tr><td id=c><i></i></table>";
    check(
        html,
        &[
            "t: 370 0 60 46",
            "a: 370 0 60 10",
            "c: 375 15 50 10",
            "b: 373 33 54 10",
        ],
    );
    // So that the borders can be drawn.
    let laid = Laid::new("<table id=t><caption style='height:20px'></caption><tr><td>x</table>");
    let (above, below) = laid.fragment_of("t").captions;
    assert_eq!((above.to_px(), below.to_px()), (20.0, 0.0));
}

#[test]
fn parts_can_be_gone() {
    check(
        "<table id=t style='border-spacing:4px'><tr style='visibility:collapse'><td><i></i>\
         <tr><td id=a><i></i></table>",
        &["t: 0 0 38 18", "a: 4 4 30 10"],
    );
    check(
        "<table id=t><col style='visibility:collapse'><tr><td><i></i><td id=a><i></i></table>",
        &["t: 0 0 30 10", "a: 0 0 30 10"],
    );
}

#[test]
fn tables_can_have_no_cells() {
    check(
        "<table id=t style='border-spacing:9px'></table>",
        &["t: 0 0 0 0"],
    );
    check(
        "<table id=t style='border-spacing:9px'><tr id=r></table>",
        &["t: 0 0 0 0", "r: 0 0 0 0"],
    );
    check(
        "<table id=t style='width:60px;height:40px'><tr id=r><tr></table>",
        &["t: 0 0 60 40", "r: 0 0 60 20"],
    );
}

#[test]
fn positioned_boxes_refer_to_parts_of_tables() {
    check(
        "<table><tr style='position:relative'><td><i style='width:50px;height:40px'></i>\
         <td id=c style='position:relative;left:5px'>\
         <i id=a style='position:absolute;right:0;bottom:0'></i>\
         <i></i><tr><td></table>",
        &["c: 55 0 30 40", "a: 55 30 30 10"],
    );
    check(
        "<table><tr id=r style='position:relative;top:7px'><td><i></i>\
         <i id=a style='position:absolute;bottom:0;left:0'></i></table>",
        &["r: 0 7 30 10", "a: 0 7 30 10"],
    );
}

#[test]
fn boxes_that_scroll_need_no_height_in_a_cell() {
    // The cell is 50 high. What is in it is 200 high, but part of that can be reached.
    for (own, expected) in [
        ("height:100%;overflow:auto", "a: 0 0 30 50"),
        (
            "height:50%;min-height:30px;overflow:scroll",
            "a: 0 10 30 30",
        ),
        ("height:100%;overflow:auto;display:flex", "a: 0 0 30 50"),
        ("height:100%;overflow:hidden", "a: 0 0 30 200"),
        ("height:100%", "a: 0 0 30 200"),
        ("height:auto;overflow:auto", "a: 0 0 30 200"),
    ] {
        let html = format!(
            "<table><tr><td style='height:50px;vertical-align:middle'><div id=a style='{own}'>\
             <i style='height:200px'></i></div></table>"
        );
        check(&html, &[expected]);
    }
    // There is nothing that it could be a part of.
    check(
        "<table><tr><td><div id=a style='height:100%;overflow:auto'>\
         <i style='height:200px'></i></div></table>",
        &["a: 0 0 30 200"],
    );
}

#[test]
fn huge_spans_are_no_trouble() {
    // Columns that no cell begins in are one, and rows end with their group.
    check(
        "<table id=t><tr><td colspan=1000 rowspan=65534><i></i><td id=a><i></i></table>",
        &["t: 0 0 60 10", "a: 30 0 30 10"],
    );
    let cells = "<td colspan=1000>".repeat(300);
    let html = format!("<table>{}</table>", format!("<tr>{cells}").repeat(30));
    // It ends, whether within its budget or not.
    let _ = lay_out(&html, 1_000_000);
    let deep = "<table><tr><td>".repeat(200);
    let _ = lay_out(&deep, 1_000_000);
}
