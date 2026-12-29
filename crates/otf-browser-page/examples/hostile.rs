//! Lays out one page and tells what that took, for `scripts/check-hostile.py`.
//!
//! The input is the page. Each line of the output is a stage, how it ended, the
//! milliseconds until then, and the most memory that was in use until then, in MiB.

#![forbid(unsafe_code)]

use std::error::Error;
use std::io::{Read, stdin};
use std::time::Instant;

use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_dom::NodeData;
use otf_browser_layout::{Layout, Length, Size, Source};
use otf_browser_page::{
    Fonts, LAYOUT_WORK, STYLE_WORK, canvas, parse_document, scrolls_window, special, style_all,
};
use otf_browser_paint::{View, paint};
use otf_browser_style::{Origin, PageState, Rules, StyleSheet};

/// The most memory that this process had, in MiB.
fn memory() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    let number = line.and_then(|line| line.split_whitespace().next());
    number.and_then(|n| n.parse::<u64>().ok()).unwrap_or(0) / 1024
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut html = String::new();
    stdin().read_to_string(&mut html)?;
    let fonts = Fonts::bundled();
    let start = Instant::now();
    let tell = |stage: &str, end: &str| {
        println!(
            "{stage}\t{end}\t{}\t{}",
            start.elapsed().as_millis(),
            memory()
        );
    };
    macro_rules! stage {
        ($name:literal, $result:expr) => {
            match $result {
                Ok(value) => {
                    tell($name, "ok");
                    value
                }
                Err(error) => {
                    tell($name, &format!("{error:?}"));
                    return Ok(());
                }
            }
        };
    }
    let document = stage!("parse", parse_document(&html));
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
        has_scripts: true,
    };
    let mut css = String::new();
    for (node, _) in document.descendants(document.root()) {
        let parent = document.parent(node).and_then(|p| document.element(p));
        if let Some(NodeData::Text(text)) = document.data(node)
            && parent.is_some_and(|parent| parent.is_html("style"))
        {
            css.push_str(text);
        }
    }
    let sheets = [
        StyleSheet::user_agent(),
        StyleSheet::new(&css, Origin::Author),
    ];
    let rules = Rules::new(&sheets, &device);
    tell("rules", "ok");
    let state = PageState::default();
    let styles = stage!(
        "style",
        style_all(&document, &state, &rules, &fonts, STYLE_WORK)
    );
    let source = Source {
        document: &document,
        style: &|node| styles.get(&node),
        scrolls_window: scrolls_window(&document, |node| styles.get(&node)),
        special: &|node| special(&document, node),
    };
    let mut layout = stage!("boxes", Layout::new(&source));
    let window = Size {
        width: Length::from_px(800.0),
        height: Length::from_px(600.0),
    };
    let fragment = stage!("layout", layout.run(window, &fonts, LAYOUT_WORK));
    // The whole window, and then the end of the page, which is found last.
    let canvas = canvas(&document, |node| styles.get(&node));
    let drawn = otf_browser_paint::Source {
        boxes: layout.boxes(),
        page: &fragment,
        canvas: canvas.and_then(|node| layout.boxes().of(node)),
        fonts: &|style, number| fonts.face(style, number),
    };
    for y in [Length::ZERO, fragment.reach.bottom] {
        let view = View {
            x: Length::ZERO,
            y,
            width: 800,
            height: 600,
            scale: 1.0,
        };
        drop(stage!("paint", paint(&drawn, &view)));
    }
    drop(fragment);
    drop(layout);
    tell("free", "ok");
    Ok(())
}
