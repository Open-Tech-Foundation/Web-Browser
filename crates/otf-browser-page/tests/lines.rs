//! Lines of text, with the fonts that come with the browser.
//!
//! Boxes of a known size stand in for words where the place matters. Text of 16 pixels in
//! lines of 20 has its baseline 16 below the top of the line.

#![forbid(unsafe_code)]
#![allow(
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    reason = "for tests"
)]

mod common;

use common::{Laid, lay_out};
use otf_browser_layout::LimitReached;

const STYLE: &str = "<!DOCTYPE html><style>
    body { margin: 0; line-height: 20px }
    p { margin: 0; width: 100px }
    i { display: inline-block; width: 40px; height: 10px }
</style>";

#[track_caller]
fn check(html: &str, expected: &[&str]) {
    let laid = Laid::new(&format!("{STYLE}{html}"));
    let found: Vec<String> = expected
        .iter()
        .map(|line| laid.show(line.split(':').next().unwrap_or_default()))
        .collect();
    assert_eq!(found, expected, "{html}");
}

#[test]
fn lines_break_where_there_is_no_more_room() {
    check(
        "<p id=p><i id=a></i> <i id=b></i> <i id=c></i>",
        &["p: 0 0 100 40", "a: 0 6 40 10", "c: 0 26 40 10"],
    );
    check("<p id=p>a<br>b<br>", &["p: 0 0 100 40"]);
    check("<p id=p><br><br>", &["p: 0 0 100 40"]);
    check(
        "<p id=p style='white-space:nowrap'>some words that go on",
        &["p: 0 0 100 20"],
    );
    check(
        "<p id=p style='white-space:pre'>a\nb\n\nc",
        &["p: 0 0 100 80"],
    );
    check("<p id=p style='width:0'>one two three", &["p: 0 0 0 60"]);
    // Only spaces make no line.
    check("<p id=p> <span> </span> ", &["p: 0 0 100 0"]);
}

#[test]
fn lines_are_aligned() {
    let cases = [
        ("", 0),
        ("text-align:center", 30),
        ("text-align:right", 60),
        ("text-align:end", 60),
        ("direction:rtl", 60),
        ("direction:rtl;text-align:end", 0),
        ("text-indent:15px", 15),
        ("text-indent:10%;direction:rtl", 50),
    ];
    for (style, x) in cases {
        check(
            &format!("<p style='{style}'><i id=a></i>"),
            &[&format!("a: {x} 6 40 10")],
        );
    }
}

#[test]
fn floating_boxes_in_a_line() {
    // Beside the line that it is in, also before what comes first.
    check(
        "<p id=p><i id=a></i><b id=f style='float:left;width:30px;height:30px'></b><i id=b></i>",
        &[
            "p: 0 0 100 40",
            "f: 0 0 30 30",
            "a: 30 6 40 10",
            "b: 30 26 40 10",
        ],
    );
    // Also where the line ends, but not after a break.
    check(
        "<p id=p><i></i><i></i> <b id=f style='float:right;width:9px;height:5px'></b><i></i>",
        &["p: 0 0 100 40", "f: 91 0 9 5"],
    );
    check(
        "<p id=p><i></i><br><b id=f style='float:right;width:9px;height:5px'></b><i></i>",
        &["p: 0 0 100 40", "f: 91 20 9 5"],
    );
    // An inline box that began in an earlier line takes no more room in this one.
    check(
        "<p id=p><span style='padding-left:40px'><i></i><br><i id=a></i>\
         <b id=f style='float:left;width:50px;height:5px'></b></span>",
        &["f: 0 20 50 5", "a: 50 26 40 10"],
    );
    // Below it, if there is no room left.
    check(
        "<p id=p><i></i><i id=a></i><b id=f style='float:right;width:30px;height:5px'></b><i></i>",
        &["p: 0 0 100 40", "f: 70 20 30 5", "a: 40 6 40 10"],
    );
    // A line goes on below what leaves too little room.
    check(
        "<p id=p><b style='float:left;width:70px;height:33px'></b><i id=a></i>",
        &["p: 0 0 100 53", "a: 0 39 40 10"],
    );
    // After the last break it is below the text.
    check(
        "<p id=p>a<br><b id=f style='float:left;width:30px;height:5px'></b>",
        &["p: 0 0 100 20", "f: 0 20 30 5"],
    );
}

#[test]
fn inline_boxes_have_edges() {
    check(
        "<p id=p><span id=s style='padding:3px 5px;border:1px solid;margin:50px 2px'><i id=a></i></span>",
        &["p: 0 0 100 20", "a: 8 6 40 10"],
    );
    let laid = Laid::new(&format!(
        "{STYLE}<p><span id=s style='padding:3px 5px;border:1px solid'><i></i></span>"
    ));
    // As high as the font, whatever the line height, and its edges.
    assert_eq!(laid.show("s"), "s: 0 -5 52 30");
}

#[test]
fn boxes_are_aligned_in_the_line() {
    let page = |align: &str| {
        format!(
            "<p id=p><i id=a style='vertical-align:{align}'></i>\
             <i style='height:60px'></i>"
        )
    };
    // The large one reaches 60 up from the baseline, and the text 4 below it.
    for (align, y) in [
        ("baseline", "50"),
        ("top", "0"),
        ("bottom", "54"),
        ("5px", "45"),
        ("-3px", "53"),
        ("50%", "40"),
    ] {
        check(&page(align), &["p: 0 0 100 64", &format!("a: 0 {y} 40 10")]);
    }
    // The baseline of a box with lines is that of its last one.
    check(
        "<p><i id=a style='height:auto'>a<br>b</i><i id=b></i>",
        &["a: 0 0 40 40", "b: 40 26 40 10"],
    );
    // Not if it clips them.
    check(
        "<p><i id=a style='height:auto;overflow:hidden'>a<br>b</i><i id=b></i>",
        &["a: 0 0 40 40", "b: 40 30 40 10"],
    );
}

#[test]
fn an_inline_box_makes_its_line_higher() {
    let html = "<p id=p><span style='line-height:50px'><i id=a></i></span>";
    check(html, &["p: 0 0 100 50"]);
    check(
        "<p id=p>a<span style='line-height:50px'></span>",
        &["p: 0 0 100 50"],
    );
}

#[test]
fn boxes_shrink_to_their_lines() {
    let width = |html: &str| {
        let page = format!("{STYLE}<div id=t style='float:left;width:auto'>{html}</div>");
        Laid::new(&page).size("t").0
    };
    let word = width("words");
    assert!(word > 30.0 && word < 60.0);
    assert_eq!(width(" words "), word);
    assert_eq!(width("a<br>words<br>a"), word);
    assert_eq!(width("<i></i>words"), word + 40.0);
    assert_eq!(
        width("<span style='padding:0 5px'>words</span>"),
        word + 10.0
    );
    // A floating box stands beside its own line only.
    let float = "<b style='float:left;width:10px;height:1px'></b>";
    assert_eq!(width(&format!("words{float}<br>a")), word + 10.0);
    assert_eq!(width(&format!("a{float}<br>words")), word);
    // The longest word.
    let least = format!("{STYLE}<div id=t style='width:min-content'>a words a</div>");
    assert_eq!(Laid::new(&least).size("t"), (word, 60.0));
}

#[test]
fn lines_keep_margins_apart() {
    check(
        "<div id=d style='margin-top:10px'><p id=p style='margin:20px 0'>a</p></div>",
        &["d: 0 20 800 20", "p: 0 20 100 20"],
    );
    check(
        "<div id=d>a<p id=p style='margin:20px 0'>b</p>c</div>",
        &["d: 0 0 800 100", "p: 0 40 100 20"],
    );
}

#[test]
fn text_has_glyphs() {
    let laid = Laid::new(&format!("{STYLE}<p id=p>AV <b>c"));
    let fragment = laid.fragment_of("p");
    let runs: Vec<_> = (fragment.children.iter())
        .filter_map(|child| child.fragment.text.as_ref())
        .collect();
    let bytes: Vec<Vec<usize>> = (runs.iter())
        .map(|run| run.glyphs.iter().map(|glyph| glyph.byte).collect())
        .collect();
    assert_eq!(bytes, [vec![0, 1, 2], vec![3]]);
    assert!(
        runs.iter()
            .all(|run| run.glyphs.iter().all(|glyph| glyph.id != 0))
    );
}

#[test]
fn empty_boxes_with_edges_take_room() {
    let width = |html: &str, id: &str| Laid::new(&format!("{STYLE}{html}")).size(id).0;
    let height = |html: &str| Laid::new(&format!("{STYLE}{html}")).size("p").1;
    let plain = width("<p id=p style='float:left;width:auto'>ab", "p");
    let padded = "<p id=p style='float:left;width:auto'>a<u id=u style='padding:0 5px'></u>b";
    assert!((width(padded, "p") - plain - 10.0).abs() < 0.1);
    assert!((width(padded, "u") - 10.0).abs() < 0.1);
    // They have a line also without any text, but only with an edge.
    let one = height("<p id=p>a");
    assert!((height("<p id=p><u style='padding-left:1px'></u>") - one).abs() < 0.1);
    assert!((height("<p id=p>a<br><u style='padding-left:1px'></u>") - 2.0 * one).abs() < 0.1);
    assert!((height("<p id=p>a<br><u></u>") - one).abs() < 0.1);
}

#[test]
fn wrapping_and_spaces_can_differ_in_a_line() {
    let size = |html: &str| Laid::new(&format!("{STYLE}{html}")).size("p");
    let one = size("<p id=p>a").1;
    let lines = |html: &str| (size(html).1 / one).round();
    let words = |style: &str| format!("<p id=p style='width:1px'>a <u style='{style}'>b c d</u> e");
    assert!((lines(&words("")) - 5.0).abs() < 0.1);
    assert!((lines(&words("white-space:nowrap")) - 3.0).abs() < 0.1);
    // Spaces at the end of a line count if they are kept.
    let wide = |style: &str| {
        size(&format!(
            "<p id=p style='float:left;width:auto;{style}'>ab   "
        ))
        .0
    };
    assert!(wide("white-space:pre") > wide("") + 5.0);
    let spaced = |style: &str| {
        size(&format!(
            "<p id=p style='float:left;width:auto;{style}'>a b c"
        ))
        .0
    };
    assert!((spaced("word-spacing:9px") - spaced("") - 18.0).abs() < 0.1);
}

#[test]
fn a_page_with_much_text_stops() {
    // Each of the floating boxes would have the long line tried again.
    let float = "<b style='float:left;width:1px;height:1px'></b>";
    let html = format!(
        "{STYLE}<p style='white-space:nowrap;width:999999px'>a{}{}",
        float.repeat(2_000),
        "a ".repeat(50_000)
    );
    assert!(matches!(lay_out(&html, 1_000_000), Err(LimitReached::Work)));
    // Empty boxes in a long line are only as much work as there are of them.
    let empty = "a <u></u>".repeat(20_000);
    let html = format!("{STYLE}<p style='white-space:nowrap'>{empty}");
    assert!(lay_out(&html, 1_000_000).is_ok());
    // Deep ones in many lines are more.
    let deep = "<u>".repeat(500);
    let html = format!("{STYLE}<p>{deep}{}", "a<br>".repeat(5_000));
    assert!(matches!(lay_out(&html, 1_000_000), Err(LimitReached::Work)));
    let words = format!("{STYLE}<p id=p>{}", "words ".repeat(20_000));
    assert!(lay_out(&words, 2_000_000).is_ok());
}

#[test]
fn a_font_is_found_by_its_name() {
    let height = |family: &str| {
        let html = format!("<div id=d style='line-height:normal;font-family:{family}'>x");
        let laid = Laid::new(&html);
        laid.show("d")
    };
    let first = height("sans-serif");
    assert_ne!(height("Sums"), first);
    assert_eq!(height("sums"), height("Unknown, Sums, sans-serif"));
    assert_eq!(height("None"), first);
}

#[test]
fn inline_boxes_go_to_the_top_and_bottom_of_their_line() {
    let text = "<div id=d style='width:300px'><i style='height:0'></i>";
    // The object reaches 20 pixels below the baseline that it shares with the empty box
    // around it, which itself reaches 6 above.
    let object = "<i id=o style='height:10px;vertical-align:-20px'></i>";
    for (edge, place) in [("top", "o: 80 16 40 10"), ("bottom", "o: 80 50 40 10")] {
        check(
            &format!(
                "{text}<i id=h style='height:60px;vertical-align:top'></i>\
                 <span style='line-height:0;vertical-align:{edge}'>{object}</span>"
            ),
            &["d: 0 0 300 60", "h: 40 0 40 60", place],
        );
    }
}

#[test]
fn a_float_goes_below_a_line_that_has_an_edge() {
    let float = "<b id=f style='float:left;width:100px;height:5px'></b>";
    check(
        &format!("<p id=p><span style='padding-left:30px'></span>{float}a"),
        &["f: 0 20 100 5"],
    );
    check(&format!("<p id=p><span></span>{float}a"), &["f: 0 0 100 5"]);
}

#[test]
fn a_float_is_not_above_the_word_that_it_is_in() {
    // With the float beside it, `b` would have to go to the next line, and `a` with it.
    let float = "<b id=f style='float:left;width:30px;height:5px'></b>";
    check(
        &format!("<p id=p><i></i> <u style='white-space:nowrap'><i id=a></i>{float}<i></i></u>"),
        &["a: 0 26 40 10", "f: 0 40 30 5"],
    );
    // It is beside what comes before a space.
    check(
        &format!("<p id=p><i id=a></i> {float}<i></i>"),
        &["a: 30 6 40 10", "f: 0 0 30 5"],
    );
}

#[test]
fn only_the_first_block_of_lines_is_indented() {
    let html = |before: &str| {
        format!(
            "<body style='margin:0;font-size:0'><div style='text-indent:20px'>{before}
             <img id=a data-size='5 5'></div>"
        )
    };
    let x = |before: &str| {
        let show = Laid::new(&html(before)).show("a");
        show.split(' ').nth(1).map(str::to_owned)
    };
    assert_eq!(x("").as_deref(), Some("20"));
    assert_eq!(x("<p style='float:right'></p>").as_deref(), Some("20"));
    assert_eq!(
        x("<p style='position:absolute'></p>").as_deref(),
        Some("20")
    );
    assert_eq!(x("<p></p>").as_deref(), Some("0"));
    assert_eq!(x("<b>x<p></p></b>").as_deref(), Some("0"));
}

#[test]
fn justified_lines_stay_beside_a_floating_box() {
    let height = |align: &str| {
        let laid = Laid::new(&format!(
            "<body style='margin:0'><p style='float:left;margin:0;width:80px;height:900px'></p>
             <div id=a style='font-size:28px;text-align:{align}'>{}</div>",
            "I of the to there floating and ".repeat(12)
        ));
        laid.size("a").1
    };
    assert!(height("left") < 900.0);
    assert_eq!(height("justify"), height("left"));
}

#[test]
fn what_is_at_the_top_makes_no_low_line_higher() {
    // The line ends above its baseline.
    let height = |align: &str| {
        let laid = Laid::new(&format!(
            "<body style='margin:0'><div id=a style='font-size:60px;line-height:10px'>x
             <img data-size='5 5' style='vertical-align:{align}'></div>"
        ));
        laid.size("a").1
    };
    assert_eq!(height("top"), 10.0);
    assert_eq!(height("bottom"), 10.0);
    assert!(height("baseline") > 10.0);
}

#[test]
fn a_floating_box_is_not_above_the_span_that_it_is_in() {
    let top = |html: &str| {
        let laid = Laid::new(&format!(
            "<body style='margin:0;font-size:0;line-height:0'><div style='width:30px'>
             <img data-size='20 10'>{html}</div>"
        ));
        let show = laid.show("f");
        show.split(' ').nth(2).map(str::to_owned)
    };
    let float = "<p id=f style='float:right;margin:0;width:5px;height:5px'></p>";
    let img = "<img data-size='20 10'>";
    assert_eq!(top(&format!("{float}{img}")).as_deref(), Some("0"));
    assert_eq!(top(&format!("<b>{float}</b>{img}")).as_deref(), Some("0"));
    assert_eq!(top(&format!("<b>{float}{img}</b>")).as_deref(), Some("10"));
    assert_eq!(
        top(&format!("<b><i>{float}</i>{img}</b>")).as_deref(),
        Some("10")
    );
}

#[test]
fn nobody_scrolls_to_spaces_that_hang() {
    let reach = |style: &str, html: &str| {
        let laid = Laid::new(&format!(
            "<div id=a style='width:41px;overflow:hidden;white-space:pre-wrap;{style}'>{html}</div>"
        ));
        let reach = laid.fragment_of("a").reach;
        (reach.left.to_px(), reach.right.to_px())
    };
    let long = "I    <b style='border:1px solid'>I        </b>I";
    for html in ["word        word", "<b>word        </b>word", long] {
        for style in ["", "direction:rtl"] {
            // Each edge is rounded on its own.
            let (left, right) = reach(style, html);
            assert!(
                left.max(right) <= 1.0 / 64.0,
                "{html} {style}: {left} {right}"
            );
        }
    }
    assert!(reach("", "wordword").1 > 9.0);
    assert!(reach("", "<b style='margin-right:-60px'>wordword</b>").1 > 9.0);
}

#[test]
fn fonts_are_whole_pixels_high() {
    // Unrounded, Noto Sans is 18.17 above and 4.98 below at 17 pixels. Each line with an
    // inline box would be a little higher than one without.
    let lines = "a<br><span>b</span><br>".repeat(20);
    check(
        &format!("<p id=p style='font-size:17px;line-height:24px'>{lines}"),
        &["p: 0 0 100 960"],
    );
    check(
        &format!("<p id=p style='font-size:17px;line-height:normal'>{lines}"),
        &["p: 0 0 100 920"],
    );
}

#[test]
fn what_is_less_than_nothing_wide_makes_room() {
    // The second reaches back over the first, so the line has room again.
    check(
        "<p id=p style='width:30px'><i></i><i id=a style='width:10px;margin-left:-30px'></i>",
        &["p: 0 0 30 20", "a: 10 6 10 10"],
    );
}

#[test]
fn a_no_break_space_at_the_end_of_a_line_takes_room() {
    let width = |text: &str| {
        let laid = Laid::new(&format!("{STYLE}<b id=f style='float:left'>{text}</b>"));
        laid.show("f")
    };
    assert_eq!(width("word "), width("word"));
    assert_ne!(width("word&nbsp;"), width("word"));
    assert_eq!(width("word&nbsp;"), width("&nbsp;word"));
}

#[test]
fn unicode_bidi_orders_what_is_in_a_box() {
    // Boxes that stand like letters go where the text around them does.
    let two = "<i id=a></i><i id=b style='width:20px'></i>";
    for (style, expected) in [
        ("direction:rtl", ["a: 0 6 40 10", "b: 40 6 20 10"]),
        (
            "direction:rtl;unicode-bidi:isolate",
            ["a: 20 6 40 10", "b: 0 6 20 10"],
        ),
        (
            "direction:rtl;unicode-bidi:embed",
            ["a: 20 6 40 10", "b: 0 6 20 10"],
        ),
        (
            "direction:rtl;unicode-bidi:bidi-override",
            ["a: 20 6 40 10", "b: 0 6 20 10"],
        ),
        (
            "direction:rtl;unicode-bidi:isolate-override",
            ["a: 20 6 40 10", "b: 0 6 20 10"],
        ),
        (
            "direction:rtl;unicode-bidi:plaintext",
            ["a: 0 6 40 10", "b: 40 6 20 10"],
        ),
    ] {
        check(&format!("<p><span style='{style}'>{two}</span>"), &expected);
    }
    // For a block it is what is right in it, also after a break and another block.
    check(
        &format!(
            "<p style='direction:rtl;unicode-bidi:bidi-override;text-align:left'>{two}<br>\
             <i id=c></i><i id=d style='width:10px'></i></p>"
        ),
        &[
            "a: 20 6 40 10",
            "b: 0 6 20 10",
            "c: 10 26 40 10",
            "d: 0 26 10 10",
        ],
    );
    check(
        "<p><span style='direction:rtl;unicode-bidi:isolate'><i id=a></i><i id=b></i>\
         <u style='display:block;height:5px'></u><i id=c></i><i id=d></i></span>",
        &[
            "a: 40 6 40 10",
            "b: 0 6 40 10",
            "c: 40 31 40 10",
            "d: 0 31 40 10",
        ],
    );
}

#[test]
fn empty_boxes_with_unicode_bidi_have_their_place() {
    // It is not part of the text after it, which runs the other way than the line.
    let page = |style: &str| {
        format!("<p style='direction:rtl'><span id=s style='padding-left:10px;{style}'></span>a")
    };
    let place = |style: &str| Laid::new(&format!("{STYLE}{}", page(style))).show("s");
    assert_eq!(place("unicode-bidi:isolate"), "s: 90 -1 10 22");
}

#[test]
fn plaintext_finds_its_own_direction() {
    let style = "unicode-bidi:plaintext";
    check(
        &format!("<p style='{style}'>\u{5d0}<i id=a></i><br>a<br><i id=b></i>"),
        &["b: 0 46 40 10"],
    );
    let laid = Laid::new(&format!(
        "{STYLE}<p style='{style}'><i id=a></i>\u{5d0}<br><i id=b></i>x"
    ));
    assert_eq!(laid.show("a"), "a: 60 6 40 10");
    assert_eq!(laid.show("b"), "b: 0 26 40 10");
}

#[test]
fn boxes_with_unicode_bidi_and_nothing_else_make_no_line() {
    let empty = "<span style='unicode-bidi:isolate'></span>";
    check(&format!("<p id=p>{empty}"), &["p: 0 0 100 0"]);
    check(&format!("<p id=p><i></i><br>{empty}"), &["p: 0 0 100 20"]);
    check(
        "<p id=p><i></i><span style='unicode-bidi:isolate'><br></span>",
        &["p: 0 0 100 20"],
    );
    check(
        "<p id=p><span style='unicode-bidi:bidi-override'><i></i><br></span>",
        &["p: 0 0 100 20"],
    );
}

#[test]
fn the_last_line_is_aligned_by_text_align_last() {
    let i = "<i id=a></i>";
    for (style, expected) in [
        ("text-align-last:right", "a: 60 26 40 10"),
        ("text-align-last:center", "a: 30 26 40 10"),
        ("text-align-last:end;direction:rtl", "a: 0 26 40 10"),
        ("text-align:right;text-align-last:auto", "a: 60 26 40 10"),
        ("text-align:justify;text-align-last:auto", "a: 0 26 40 10"),
        ("text-align:justify;text-align-last:right", "a: 60 26 40 10"),
        ("text-align:right;text-align-last:left", "a: 0 26 40 10"),
    ] {
        check(
            &format!("<p style='{style}'><i></i> <i></i> {i}"),
            &[expected],
        );
    }
    // Lines before a break are last ones, too, and others are not.
    check(
        "<p style='text-align-last:right'><i id=a></i><br><i id=b></i> <i></i> <i id=c></i>",
        &["a: 60 6 40 10", "b: 0 26 40 10", "c: 60 46 40 10"],
    );
    // Both edges, by the space between them.
    check(
        "<p style='text-align-last:justify'><i id=a></i> <i id=b></i>",
        &["a: 0 6 40 10", "b: 60 6 40 10"],
    );
}

#[test]
fn text_align_last_can_match_the_parent() {
    // The end of the parent is on the left, whatever the direction of the block.
    check(
        "<div style='direction:rtl;text-align-last:end'>\
         <p style='direction:ltr;text-align-last:match-parent'><i id=a></i></div>",
        &["a: 700 6 40 10"],
    );
}

#[test]
fn an_inline_box_begins_on_the_side_of_its_own_direction() {
    // Its end is on the left, which is where its last line has the padding.
    let page = |style: &str| {
        format!("<p><span style='padding-left:10px;{style}'><i id=a></i><br><i id=b></i></span>")
    };
    check(&page(""), &["a: 10 6 40 10", "b: 0 26 40 10"]);
    for style in ["direction:rtl", "direction:rtl;unicode-bidi:isolate"] {
        check(&page(style), &["a: 0 6 40 10", "b: 10 26 40 10"]);
    }
}

#[test]
fn spaces_before_the_end_of_a_box_with_unicode_bidi_go() {
    let right = |inside: &str| {
        let page = format!("{STYLE}<p style='text-align:right'>{inside}");
        Laid::new(&page).show("a")
    };
    let expected = "a: 60 6 40 10";
    assert_eq!(right("<i id=a></i> "), expected);
    let isolate = "<span style='unicode-bidi:isolate'><i id=a></i> </span>";
    assert_eq!(right(isolate), expected);
}
