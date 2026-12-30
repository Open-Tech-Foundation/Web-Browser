//! Draws the page in standard input, 800 by 600, as a PPM picture in standard output:
//! `picture [scale] < page.html > page.ppm`.

#![forbid(unsafe_code)]

use std::error::Error;
use std::io::{Read, Write, stdin, stdout};

use otf_browser_page::{Drawing, Fonts, OpenPage, PageView};

fn main() -> Result<(), Box<dyn Error>> {
    let scale: f64 = std::env::args()
        .nth(1)
        .map_or(Ok(1.0), |scale| scale.parse())?;
    let mut html = String::new();
    stdin().read_to_string(&mut html)?;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is small"
    )]
    let view = PageView {
        x: 0.0,
        y: 0.0,
        width: (800.0 * scale) as u32,
        height: (600.0 * scale) as u32,
        scale,
    };
    let fonts = Fonts::bundled();
    let drawing = Drawing::new(&fonts);
    let (scene, _) = OpenPage::new(&html, fonts)?.scene(&view)?;
    let pixels = drawing.draw(&scene, &view)?;
    let (colors, _) = pixels.as_chunks::<4>();
    let bytes: Vec<u8> = colors
        .iter()
        .flat_map(|[r, g, b, _]| [*r, *g, *b])
        .collect();
    let mut out = stdout().lock();
    write!(out, "P6\n{} {}\n255\n", view.width, view.height)?;
    Ok(out.write_all(&bytes)?)
}
