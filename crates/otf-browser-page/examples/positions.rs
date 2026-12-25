//! Tells where the boxes of pages are, for `scripts/check-chrome.py`.
//!
//! Each line of the input is a page in hexadecimal, for a window of 800 by 600 pixels, or
//! `font`, the name of a font, and its file in hexadecimal, for the pages after it.
//! Each line of the output has the place and size of each element with an ID, as
//! `id x y width height`, with `;` between them. If its content can be scrolled, the size
//! of that follows for `id-inside`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::error::Error;
use std::io::{BufWriter, Write, stdin, stdout};

use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_layout::{Fragment, Layout, Length, Natural, Size, Source, Special};
use otf_browser_page::{Fonts, parse_document, scrolls_window, special, style_all};
use otf_browser_style::{PageState, Rules, StyleSheet};

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(stdout().lock());
    let mut fonts = Fonts::bundled();
    for line in stdin().lines() {
        let line = line?;
        if let Some((name, file)) = line.strip_prefix("font ").and_then(|l| l.split_once(' ')) {
            if !fonts.add(name, &bytes(file)?) {
                return Err("no font".into());
            }
            continue;
        }
        let page = String::from_utf8(bytes(&line)?)?;
        writeln!(out, "{}", positions(&page, &fonts)?)?;
    }
    Ok(out.flush()?)
}

fn bytes(hex: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let pairs = hex.as_bytes().chunks(2);
    let bytes = pairs.map(|pair| u8::from_str_radix(&String::from_utf8_lossy(pair), 16));
    Ok(bytes.collect::<Result<_, _>>()?)
}

fn positions(html: &str, fonts: &Fonts) -> Result<String, Box<dyn Error>> {
    let document = parse_document(html)?;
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
    let sheets = [StyleSheet::user_agent()];
    let rules = Rules::new(&sheets, &device);
    let styles = style_all(
        &document,
        &PageState::default(),
        &rules,
        fonts,
        1_000_000_000,
    )?;
    let source = Source {
        document: &document,
        style: &|node| styles.get(&node),
        scrolls_window: scrolls_window(&document, |node| styles.get(&node)),
        // An image is as large as its picture says that it is.
        special: &|node| {
            let element = document.element(node)?;
            if !element.is_html("canvas") {
                return special(&document, node);
            }
            let size = |name| element.attribute(name)?.parse::<f64>().ok();
            let (width, height) = (size("width"), size("height"));
            let ratio = width.zip(height).map(|(width, height)| width / height);
            Some(Special::Replaced(Natural {
                width,
                height,
                ratio,
            }))
        },
    };
    let mut layout = Layout::new(&source)?;
    let window = Size {
        width: Length::from_px(800.0),
        height: Length::from_px(600.0),
    };
    let fragment = layout.run(window, fonts, 1_000_000)?;
    // An element in several lines has a part in each.
    let mut found: BTreeMap<String, [f64; 4]> = BTreeMap::new();
    let mut rest: Vec<(Length, Length, &Fragment)> = vec![(Length::ZERO, Length::ZERO, &fragment)];
    while let Some((x, y, fragment)) = rest.pop() {
        let node = layout.boxes().get(fragment.source).and_then(|b| b.node);
        let id = node.and_then(|node| document.element(node)?.attribute("id"));
        // Text has the element that it is in as its box in the tree.
        if let Some(id) = id.filter(|_| fragment.text.is_none()) {
            let [x, y, width, height] =
                [x, y, fragment.size.width, fragment.size.height].map(Length::to_px);
            let part = [x, y, x + width, y + height];
            let all = found.entry(id.to_owned()).or_insert(part);
            for (side, (all, one)) in all.iter_mut().zip(part).enumerate() {
                *all = if side < 2 { all.min(one) } else { all.max(one) };
            }
        }
        // What can be scrolled to counts like the box of another element.
        let scrolls = layout.boxes().get(fragment.source);
        let scrolls = scrolls.filter(|b| b.scrolls() && fragment.text.is_none());
        if let Some((id, source)) = id.zip(scrolls) {
            let Fragment {
                size,
                border,
                reach,
                ..
            } = fragment;
            let (at_right, at_bottom) = source.begins();
            let across = if at_right { reach.left } else { reach.right };
            let down = if at_bottom { reach.top } else { reach.bottom };
            let width = size.width - border.across() + across;
            let height = size.height - border.down() + down;
            let inside = [0.0, 0.0, width.to_px(), height.to_px()];
            found.insert(format!("{id}-inside"), inside);
        }
        for child in &fragment.children {
            rest.push((x + child.at.x, y + child.at.y, &child.fragment));
        }
    }
    let found = found.iter().map(|(id, [left, top, right, bottom])| {
        format!("{id} {left} {top} {} {}", right - left, bottom - top)
    });
    Ok(found.collect::<Vec<_>>().join(";"))
}
