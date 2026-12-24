//! Answers media queries, for `scripts/check-media.py`.
//!
//! Each line of the input is a width, a height and media queries in hexadecimal.
//! Each line of the output has the answer to each query.

#![forbid(unsafe_code)]

use std::error::Error;
use std::io::{BufWriter, Write, stdin, stdout};

use otf_browser_css::{Contrast, Device, FontSizes, Source, Units};

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(stdout().lock());
    for line in stdin().lines() {
        let line = line?;
        let mut words = line.split(' ');
        let mut next = || words.next().ok_or("a word is missing");
        let (width, height, hex) = (next()?.parse()?, next()?.parse()?, next()?);
        let bytes: Result<Vec<u8>, _> = hex
            .as_bytes()
            .chunks(2)
            .map(|pair| u8::from_str_radix(&String::from_utf8_lossy(pair), 16))
            .collect();
        let font = FontSizes::assumed(16.0);
        let device = Device {
            units: Units {
                font,
                root_font: font,
                width,
                height,
            },
            pixel_ratio: 1.0,
            is_dark: false,
            reduces_motion: false,
            contrast: Contrast::Any,
            has_scripts: true,
        };
        let source = Source::new(&String::from_utf8(bytes?)?);
        let answers: Vec<String> = device
            .answers(&source.values())
            .map(|answer| format!("{answer:?}"))
            .collect();
        writeln!(out, "{}", answers.join(" "))?;
    }
    Ok(out.flush()?)
}
