//! Draws the page in standard input, 800 by 600, as a PPM picture in standard output:
//! `picture [scale] < page.html > page.ppm`.

#![forbid(unsafe_code)]
#![allow(clippy::arithmetic_side_effects, reason = "for a check")]

use std::collections::HashMap;
use std::error::Error;
use std::io::{Read, Write, stdin, stdout};

use otf_2d_engine_cpu::{CpuRenderer, PixelFormat, Pixmap, RenderParams};
use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_dom::{Document, NodeData, NodeId};
use otf_browser_layout::{Layout, Length, Size, Source};
use otf_browser_page::{
    Fonts, LAYOUT_WORK, STYLE_WORK, canvas, parse_document, scrolls_window, special, style_all,
};
use otf_browser_paint::{View, paint};
use otf_browser_style::{Origin, PageState, Rules, Style, StyleSheet};

fn css(document: &Document) -> String {
    let mut css = String::new();
    for (node, _) in document.descendants(document.root()) {
        let around = document
            .parent(node)
            .and_then(|node| document.element(node));
        if let Some(NodeData::Text(text)) = document.data(node)
            && around.is_some_and(|element| element.is_html("style"))
        {
            css.push_str(text);
        }
    }
    css
}

fn main() -> Result<(), Box<dyn Error>> {
    let scale: f64 = std::env::args()
        .nth(1)
        .map_or(Ok(1.0), |scale| scale.parse())?;
    let mut html = String::new();
    stdin().read_to_string(&mut html)?;
    let document = parse_document(&html)?;
    let font = FontSizes::assumed(16.0);
    let device = Device {
        units: Units {
            font,
            root_font: font,
            width: 800.0,
            height: 600.0,
        },
        pixel_ratio: scale,
        is_dark: false,
        reduces_motion: false,
        contrast: Contrast::Any,
        has_scripts: false,
    };
    let fonts = Fonts::bundled();
    let css = css(&document);
    let sheets = [
        StyleSheet::user_agent(),
        StyleSheet::new(&css, Origin::Author),
    ];
    let rules = Rules::new(&sheets, &device);
    let styles: HashMap<NodeId, Style> =
        style_all(&document, &PageState::default(), &rules, &fonts, STYLE_WORK)?;
    let source = Source {
        document: &document,
        style: &|node| styles.get(&node),
        scrolls_window: scrolls_window(&document, |node| styles.get(&node)),
        special: &|node| special(&document, node),
    };
    let mut layout = Layout::new(&source)?;
    let window = Size {
        width: Length::from_px(800.0),
        height: Length::from_px(600.0),
    };
    let page = layout.run(window, &fonts, LAYOUT_WORK)?;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is small"
    )]
    let (width, height) = ((800.0 * scale) as u32, (600.0 * scale) as u32);
    let canvas = canvas(&document, |node| styles.get(&node));
    let scene = paint(
        &otf_browser_paint::Source {
            boxes: layout.boxes(),
            page: &page,
            canvas: canvas.and_then(|node| layout.boxes().of(node)),
            fonts: &|style, number| fonts.face(style, number),
        },
        &View {
            x: Length::ZERO,
            y: Length::ZERO,
            width,
            height,
            scale,
        },
    )?;
    let files = fonts.files();
    let mut params = RenderParams::new(width, height);
    params.fonts = Some(&files);
    let mut pixels = Pixmap::new(width, height, PixelFormat::Rgba8Premul);
    CpuRenderer::new()
        .render(&scene, &mut pixels.as_target(), &params)
        .map_err(|error| format!("{error:?}"))?;
    let mut out = stdout().lock();
    write!(out, "P6\n{width} {height}\n255\n")?;
    let (colors, _) = pixels.data().as_chunks::<4>();
    let bytes: Vec<u8> = colors
        .iter()
        .flat_map(|[r, g, b, _]| [*r, *g, *b])
        .collect();
    Ok(out.write_all(&bytes)?)
}
