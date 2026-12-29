//! A page, a style sheet, and another one that takes its place, with U+0001 between
//! them. Nothing may panic or take long, and going from the first style sheet to the
//! second must give the same as starting with the second. That is also drawn.
//!
//! An input counts as one that reaches this if both are laid out, and differ.
#![no_main]

use std::collections::HashMap;
use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_dom::{Document, NodeId};
use otf_browser_fuzz::record;
use otf_browser_layout::{Change, Fragment, Layout, Length, Natural, Size, Source, Special};
use otf_browser_page::{Fonts, canvas, parse_document, scrolls_window, special, style_all};
use otf_browser_paint::{PaintError, View, paint};
use otf_browser_style::{Impact, Origin, PageState, Rules, Style, StyleSheet};

const PAGE: &str = "<body><div class=a>x<p class=b><b class=c>y<i class=a> z</i></b><img>\
    <div class=c><img class=b><div></div></div></div><p class='b c'><span class=a></span><br>";

static FONTS: LazyLock<Fonts> = LazyLock::new(Fonts::bundled);

fn styles(document: &Document, css: &str) -> Option<HashMap<NodeId, Style>> {
    let font = FontSizes::assumed(16.0);
    let device = Device {
        units: Units {
            font,
            root_font: font,
            width: 800.0,
            height: 600.0,
        },
        pixel_ratio: 1.0,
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
    style_all(document, &PageState::default(), &rules, &FONTS, 1_000_000).ok()
}

/// Everything but the names of boxes, which can differ.
fn describe(layout: &Layout, fragment: &Fragment) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = vec![fragment];
    while let Some(fragment) = rest.pop() {
        let node = layout.boxes().get(fragment.source).unwrap().node;
        let Fragment {
            size,
            border,
            padding,
            children,
            baselines,
            text,
            reach,
            ..
        } = fragment;
        let places: Vec<_> = children.iter().map(|c| (c.at, c.margin)).collect();
        out.push(format!(
            "{node:?} {size:?} {border:?} {padding:?} {places:?} {baselines:?} {reach:?} {text:?}"
        ));
        rest.extend(children.iter().map(|child| &*child.fragment));
    }
    out
}

fuzz_target!(|bytes: &[u8]| {
    let text = String::from_utf8_lossy(bytes);
    let mut parts = text.splitn(3, '\u{1}');
    let (first, second) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let html = format!("{PAGE}{}", parts.next().unwrap_or(""));
    let Ok(document) = parse_document(&html) else {
        return record(false);
    };
    let (Some(old), Some(new)) = (styles(&document, first), styles(&document, second)) else {
        return record(false);
    };
    let special = |node| {
        let is_image = document.element(node)?.is_html("img");
        let natural = Natural {
            width: Some(30.0),
            height: Some(20.0),
            ratio: Some(1.5),
        };
        is_image
            .then_some(Special::Replaced(natural))
            .or_else(|| special(&document, node))
    };
    let window = Size {
        width: Length::from_px(800.0),
        height: Length::from_px(600.0),
    };
    let source = Source {
        document: &document,
        style: &|node| old.get(&node),
        scrolls_window: scrolls_window(&document, |node| old.get(&node)),
        special: &special,
    };
    let mut layout = Layout::new(&source).unwrap();
    let before = layout.run(window, &*FONTS, 100_000);
    let before = before.map(|top| describe(&layout, &top));

    let source = Source {
        document: &document,
        style: &|node| new.get(&node),
        scrolls_window: scrolls_window(&document, |node| new.get(&node)),
        special: &special,
    };
    let changes: Vec<Change> = document
        .descendants(document.root())
        .filter(|(node, _)| match (old.get(node), new.get(node)) {
            (Some(old), Some(new)) => old.computed.impact(&new.computed) != Impact::None,
            _ => false,
        })
        .map(|(node, _)| Change::Style(node))
        .collect();
    layout.change(&source, &changes).unwrap();
    let mut fresh = Layout::new(&source).unwrap();
    // The one that has kept answers needs no more work.
    if let Ok(expected) = fresh.run(window, &*FONTS, 100_000) {
        let updated = layout.run(window, &*FONTS, 100_000).unwrap();
        let scene = paint(
            &otf_browser_paint::Source {
                boxes: layout.boxes(),
                page: &updated,
                canvas: canvas(&document, |node| new.get(&node))
                    .and_then(|node| layout.boxes().of(node)),
                fonts: &|style, number| FONTS.face(style, number),
            },
            &View {
                x: Length::ZERO,
                y: Length::ZERO,
                width: 800,
                height: 600,
                scale: 1.0,
            },
        );
        assert!(!matches!(scene, Err(PaintError::Refused(_))), "{scene:?}");
        let updated = describe(&layout, &updated);
        assert_eq!(updated, describe(&fresh, &expected));
        record(before.is_ok_and(|before| before != updated));
    } else {
        record(false);
    }
});
