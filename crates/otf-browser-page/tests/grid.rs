//! Grids.

#![forbid(unsafe_code)]
#![allow(clippy::expect_used, clippy::panic, reason = "for tests")]

mod common;

use std::fmt::Write as _;

use common::Laid;

#[track_caller]
fn check(html: &str, expected: &[&str]) {
    let laid = Laid::new(&format!("<body style='margin:0;font-size:0'>{html}"));
    for expected in expected {
        let id = expected.split(':').next().expect("an ID");
        assert_eq!(laid.show(id), *expected);
    }
}

/// A grid with items that have the IDs `a`, `b`, `c` and so on, and these styles.
fn grid(style: &str, items: &[&str]) -> String {
    let mut html = format!("<div id=g style='display:grid;{style}'>");
    for (id, style) in ('a'..).zip(items) {
        let _ = write!(html, "<div id={id} style='{style}'></div>");
    }
    html + "</div>"
}

#[test]
fn items_fill_their_areas() {
    let tracks = "grid-template:20px 30px / 100px 50px;gap:5px 10px;";
    check(
        &grid(tracks, &["", "", "", ""]),
        &[
            "g: 0 0 800 55",
            "a: 0 0 100 20",
            "b: 110 0 50 20",
            "c: 0 25 100 30",
            "d: 110 25 50 30",
        ],
    );
    check(
        &grid(&format!("{tracks}direction:rtl"), &["", ""]),
        &["a: 700 0 100 20", "b: 640 0 50 20"],
    );
    check(
        &grid(&format!("{tracks}grid-auto-flow:column"), &["", ""]),
        &["a: 0 0 100 20", "b: 0 25 100 30"],
    );
}

#[test]
fn lines_have_numbers_and_names() {
    let tracks = "grid-template:\"x x y\" 10px \"z z y\" 20px / 10px [m] 20px 30px [m];";
    let at = |item: &str| grid(tracks, &[item]);
    check(&at("grid-area:y"), &["a: 30 0 30 30"]);
    check(&at("grid-area:z"), &["a: 0 10 30 20"]);
    check(&at("grid-column:-2;grid-row:2"), &["a: 30 10 30 20"]);
    check(&at("grid-column:m / m 2"), &["a: 10 0 50 10"]);
    check(&at("grid-column:3 / 1"), &["a: 0 0 30 10"]);
    check(&at("grid-column:y-start / span 1"), &["a: 30 0 30 10"]);
    check(&at("grid-column:span 2 / 4"), &["a: 10 0 50 10"]);
    // One of a name that does not exist is after all others.
    check(
        &grid(
            &format!("{tracks}grid-auto-columns:7px"),
            &["grid-column:nothing"],
        ),
        &["a: 67 0 7 10"],
    );
    // One before the first moves that.
    check(
        &grid(
            &format!("{tracks}grid-auto-columns:7px"),
            &["grid-column:-5 / 1", "grid-column:1;grid-row:1"],
        ),
        &["a: 0 0 7 10", "b: 7 0 10 10"],
    );
}

#[test]
fn free_cells_are_found() {
    let tracks = "grid-template-columns:repeat(3,10px);grid-auto-rows:10px;";
    let items = ["grid-column:2", "grid-column:span 2", "", ""];
    check(
        &grid(tracks, &items),
        &[
            "a: 10 0 10 10",
            "b: 0 10 20 10",
            "c: 20 10 10 10",
            "d: 0 20 10 10",
        ],
    );
    check(
        &grid(&format!("{tracks}grid-auto-flow:dense"), &items),
        &["b: 0 10 20 10", "c: 0 0 10 10", "d: 20 0 10 10"],
    );
    // Those with a row go before those without.
    check(
        &grid(tracks, &["", "grid-row:1"]),
        &["a: 10 0 10 10", "b: 0 0 10 10"],
    );
    check(
        &grid(tracks, &["", "order:-1"]),
        &["a: 10 0 10 10", "b: 0 0 10 10"],
    );
}

#[test]
fn tracks_repeat_as_often_as_they_fit() {
    let auto = |kind: &str| {
        format!("width:350px;gap:10px;grid-template-columns:repeat({kind},minmax(100px,1fr))")
    };
    check(
        &grid(&auto("auto-fill"), &["", ""]),
        &["a: 0 0 110 0", "b: 120 0 110 0"],
    );
    check(
        &grid(&auto("auto-fit"), &["", ""]),
        &["a: 0 0 170 0", "b: 180 0 170 0"],
    );
    check(
        &grid(
            "width:100px;grid-template-columns:40px repeat(auto-fill,20px)",
            &["grid-column:-2"],
        ),
        &["a: 80 0 20 0"],
    );
    // Without a height they fill the least one there is.
    check(
        &grid(
            "min-height:50px;grid-template-rows:repeat(auto-fill,20px)",
            &["grid-row:-2"],
        ),
        &["g: 0 0 800 60", "a: 0 40 800 20"],
    );
}

#[test]
fn percentages_count_for_how_often_tracks_repeat() {
    let auto = "grid-template-columns:repeat(auto-fill,100px);";
    let inside = |style: &str| {
        format!(
            "<div style='width:600px'>{}</div>",
            grid(&format!("{auto}{style}"), &["grid-column:-2"])
        )
    };
    for width in ["max-content", "min-content", "fit-content"] {
        check(
            &inside(&format!("width:{width};max-width:50%")),
            &["g: 0 0 300 0", "a: 200 0 100 0"],
        );
    }
    check(
        &inside("width:max-content;max-width:300px;box-sizing:border-box;padding:0 10%"),
        &["g: 0 0 220 0", "a: 60 0 100 0"],
    );
    check(&inside("float:left;max-width:50%"), &["g: 0 0 300 0"]);
    check(
        &inside("position:absolute;max-width:50%"),
        &["g: 0 0 400 0"],
    );
    check(
        &format!(
            "<div style='width:600px;display:flex'>{}</div>",
            grid(&format!("{auto}max-width:50%"), &["grid-column:-2"])
        ),
        &["g: 0 0 300 0"],
    );
    // In a box that is itself as wide as its content they are of nothing yet.
    check(
        &format!(
            "<div style='width:600px'><div id=o style='float:left'>{}</div></div>",
            grid(&format!("{auto}max-width:50%"), &[""])
        ),
        &["o: 0 0 100 0", "g: 0 0 50 0"],
    );
}

#[test]
fn tracks_follow_their_content() {
    let wide = "width:100px;height:10px";
    check(
        &grid("grid-template-columns:auto auto;width:400px", &[wide, ""]),
        &["b: 250 0 150 10"],
    );
    check(
        &grid(
            "grid-template-columns:max-content 1fr;width:400px",
            &[wide, ""],
        ),
        &["b: 100 0 300 10"],
    );
    // Its content keeps a 1fr track open, unless its least size is 0.
    check(
        &grid("grid-template-columns:1fr 1fr;width:150px", &[wide, ""]),
        &["b: 100 0 50 10"],
    );
    check(
        &grid(
            "grid-template-columns:repeat(2,minmax(0,1fr));width:150px",
            &[wide, ""],
        ),
        &["b: 75 0 75 10"],
    );
    check(
        &grid(
            "grid-template-columns:auto auto;width:0",
            &["grid-column:span 2;width:100px"],
        ),
        &["a: 0 0 100 0"],
    );
    // It is as wide as they are.
    check(
        &grid(
            "float:left;grid-template-columns:auto 20px 30px;gap:5px",
            &[wide],
        ),
        &["g: 0 0 160 10"],
    );
}

#[test]
fn percentages_of_rows_are_of_the_height_without_them() {
    check(
        &grid(
            "grid-template-rows:50% 20px;row-gap:10%",
            &["height:80px", ""],
        ),
        &["g: 0 0 800 100", "a: 0 0 800 80", "b: 0 60 800 20"],
    );
    check(
        &grid("height:200px;grid-template-rows:50% 1fr", &["", ""]),
        &["a: 0 0 800 100", "b: 0 100 800 100"],
    );
}

#[test]
fn everything_can_be_aligned() {
    let tracks = "width:200px;height:100px;grid-template:40px / 60px 60px;";
    let item = "width:20px;height:10px";
    let with = |style: &str| grid(&format!("{tracks}{style}"), &[item, item]);
    check(
        &with("place-items:center end"),
        &["a: 40 15 20 10", "b: 100 15 20 10"],
    );
    check(
        &with("place-content:end space-between"),
        &["a: 0 60 20 10", "b: 140 60 20 10"],
    );
    check(
        &grid(
            tracks,
            &[
                "width:20px;height:10px;margin:auto",
                "place-self:end;width:5px;height:5px",
            ],
        ),
        &["a: 20 15 20 10", "b: 115 35 5 5"],
    );
    // What is too large sticks out where text ends, if it has to be safe.
    let large = "width:100px;justify-self:";
    check(
        &grid(tracks, &[&format!("{large}center")]),
        &["a: -20 0 100 40"],
    );
    check(
        &grid(tracks, &[&format!("{large}safe center")]),
        &["a: 0 0 100 40"],
    );
}

#[test]
fn items_share_a_line_of_text() {
    let html = "<div style='display:grid;grid-template-columns:50px 50px;align-items:baseline'>
        <div id=a style='padding-top:30px;font-size:10px'>x</div>
        <div id=b style='font-size:10px'>x</div></div>";
    let laid = Laid::new(&format!("<body style='margin:0'>{html}"));
    let top = |id: &str| {
        let place = laid.show(id);
        let y = place.split(' ').nth(2).expect("a place");
        y.parse::<f64>().expect("a number")
    };
    assert_eq!((top("a"), top("b")), (0.0, 30.0));
}

#[test]
fn positioned_ones_refer_to_lines() {
    let tracks = "position:relative;padding:5px;grid-template:20px 30px / 100px 50px;";
    let at = |style: &str| grid(tracks, &[&format!("position:absolute;{style}")]);
    check(&at("inset:0"), &["g: 0 0 800 60", "a: 0 0 800 60"]);
    check(&at("inset:0;grid-area:2 / 2"), &["a: 105 25 695 35"]);
    check(&at("inset:0;grid-area:1 / 1 / 2 / 2"), &["a: 5 5 100 20"]);
    check(
        &at("grid-area:1 / 1 / 2 / 2;place-self:end;width:10px;height:10px"),
        &["a: 95 15 10 10"],
    );
    // Also those that are deeper in it, but not if they refer to something else.
    let inside = "<div id=x style='position:absolute;inset:0;grid-area:1 / 2 / 2 / 3'></div>";
    let item = |style: &str| {
        format!("<div style='display:grid;{tracks}'><div style='{style}'>{inside}</div></div>")
    };
    check(&item(""), &["x: 105 5 50 20"]);
    check(&item("position:relative"), &["x: 5 5 100 20"]);
}

#[test]
fn offsets_are_of_the_area() {
    check(
        &grid(
            "width:300px;grid-template:80px / 100px",
            &["position:relative;left:50%;top:25%"],
        ),
        &["a: 50 20 100 80"],
    );
}

#[test]
fn hostile_grids_end() {
    let end = |html: &str| {
        // It is laid out, or there was too much work: only the time matters.
        let _ = common::lay_out(html, 1_000_000);
    };
    // Lines that are far away.
    end(&grid(
        "",
        &[
            "grid-area:1000000 / 1000000",
            "grid-area:-1000000 / span 1000000",
        ],
    ));
    let mut many = String::from("<div style='display:grid;grid-auto-flow:dense'>");
    for i in 0..3000 {
        let span = i % 900;
        let _ = write!(
            many,
            "<i style='grid-column:span {span};grid-row:span 9000'></i>"
        );
    }
    end(&many);
    end(&grid(
        "grid-template-columns:repeat(10000,repeat(auto-fill,1px))",
        &[""; 50],
    ));
    end(
        &"<div style='display:grid;grid-template:repeat(5000,auto) / repeat(5000,1fr)'>"
            .repeat(200),
    );
    end(&"<div style='display:grid;align-items:baseline;height:90%'>x".repeat(500));
}

#[test]
fn grids_inside_each_other_do_not_take_long() {
    for style in [
        "",
        "grid-template-columns:1fr auto",
        "grid-template-rows:auto 50%",
        "align-items:baseline",
        "height:90%",
        "place-items:center",
    ] {
        let html = format!("<div style='display:grid;{style}'>").repeat(200) + "<p>word";
        let result = common::lay_out(&html, 100_000);
        assert!(result.is_ok(), "{style}");
    }
}

#[test]
fn height_limits_count_for_repeated_columns_through_the_ratio() {
    let columns = "float:left;aspect-ratio:1;grid-template-columns:repeat(auto-fill,50px);";
    check(
        &grid(&format!("{columns}min-height:60px"), &[]),
        &["g: 0 0 100 100"],
    );
    check(
        &grid(&format!("{columns}max-height:120px"), &[]),
        &["g: 0 0 100 100"],
    );
}

#[test]
fn an_ideal_width_knows_how_high_the_rows_are() {
    // The image is as high as half of its row, which is as high as the image alone.
    check(
        "<div id=g style='float:left;display:grid'>\
         <img id=a data-size='200 40' style='display:block;max-height:50%'></div>",
        &["g: 0 0 100 40", "a: 0 0 100 20"],
    );
}

#[test]
fn the_grid_itself_can_be_scrolled_to() {
    let reach = |style: &str| {
        let laid = Laid::new(&grid(&format!("overflow:hidden;{style}"), &[]));
        let reach = laid.fragment_of("g").reach;
        [reach.top, reach.right, reach.bottom, reach.left].map(|side| side.to_px())
    };
    let tracks = "width:20px;height:30px;grid-template:50px / 90px;";
    assert_eq!(reach(tracks), [0.0, 70.0, 20.0, 0.0]);
    assert_eq!(
        reach(&format!("{tracks}direction:rtl")),
        [0.0, 0.0, 20.0, 70.0]
    );
}
