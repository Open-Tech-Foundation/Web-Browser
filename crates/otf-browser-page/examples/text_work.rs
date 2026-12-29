//! How long one call to Fonts can take under a limit of its work: the measurements behind
//! `TEXT_WORK` (docs/DECISIONS.md).
//!
//! For each kind of text it finds the longest one that each limit allows, and prints how
//! many bytes that are and how long the slowest calls took, in milliseconds.
//!
//!     cargo run --release -p otf-browser-page --example text_work [LIMIT...]

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use otf_browser_page::TEXT_WORK;
use otf_fonts_core::{Font, Variations};
use otf_fonts_layout::{
    Error, InlineBox, InlineEdge, LayoutOptions, LineOptions, Paragraph, Span, Style,
};
use otf_fonts_shape::Shaper;

/// The slowest call of each kind.
#[derive(Clone, Copy, Default)]
struct Times {
    new: Duration,
    line: Duration,
    least: Duration,
}

/// Text made of `count` parts, and the inline boxes in it.
fn text(kind: &str, count: usize) -> (String, Vec<InlineBox>) {
    let edge = InlineEdge::new(0.0, 0.0, 1.0);
    let new = |range| InlineBox::new(range).edges(edge, edge);
    match kind {
        "words" => ("word ".repeat(count), Vec::new()),
        "no breaks" => ("a".repeat(count), Vec::new()),
        "Hebrew" => ("אב ".repeat(count), Vec::new()),
        "both ways" => ("א a 1 ".repeat(count), Vec::new()),
        "marks" => (format!("a{}", "\u{301}".repeat(count)), Vec::new()),
        "breaks" => ("a\n".repeat(count), Vec::new()),
        "boxes" => {
            let boxes = (0..count).map(|at| new(at..at.saturating_add(1))).collect();
            ("a".repeat(count), boxes)
        }
        // Around many lines, each of which has a piece of all.
        _ => {
            let text = "a ".repeat(count);
            let boxes = (0..count.min(1000)).map(|_| new(0..text.len())).collect();
            (text, boxes)
        }
    }
}

fn run(shapers: &[Shaper], kind: &str, count: usize, limit: u64) -> Result<Times, Error> {
    let (text, boxes) = text(kind, count);
    let mut options = LayoutOptions::new(16.0).max_work(limit);
    options.shape.max_len = 1 << 22;
    let style = Style::new(shapers, 16.0);
    let spans = [Span::text(0..text.len(), style)];
    let mut times = Times::default();
    let start = Instant::now();
    let paragraph = Paragraph::new(&text, &style, &spans, &boxes, &options)?;
    times.new = start.elapsed();
    let start = Instant::now();
    paragraph.min_content_width()?;
    times.least = start.elapsed();
    for width in [600.0, f32::MAX] {
        let mut at = 0;
        // The first ones are as slow as the others.
        for _ in 0..20 {
            let start = Instant::now();
            let Some(line) = paragraph.line(at, &LineOptions::new(width))? else {
                break;
            };
            times.line = times.line.max(start.elapsed());
            at = line.next;
        }
    }
    Ok(times)
}

fn main() -> Result<(), Error> {
    let fonts = otf_fonts_bundled::FONTS.iter().filter_map(|font| {
        let font = Font::from_bytes(Arc::from(font.data), 0).ok()?;
        Shaper::new(&font, &Variations::new()).ok()
    });
    let shapers: Vec<Shaper> = fonts.collect();
    let given: Vec<u64> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let limits = if given.is_empty() {
        vec![TEXT_WORK]
    } else {
        given
    };
    for limit in limits {
        println!("limit {limit}: bytes, then new / line / least width in ms");
        for kind in [
            "words",
            "no breaks",
            "Hebrew",
            "both ways",
            "marks",
            "breaks",
            "boxes",
            "nested",
        ] {
            let (mut most, mut step) = (0, 1 << 19);
            let mut times = Times::default();
            while step > 0 {
                let more = usize::saturating_add(most, step);
                if let Ok(found) = run(&shapers, kind, more, limit) {
                    (most, times) = (more, found);
                }
                step = if step > 64 { step / 2 } else { 0 };
            }
            let ms = |time: Duration| time.as_secs_f64() * 1000.0;
            println!(
                "{kind:10} {:>9} {:>8.1} {:>8.1} {:>8.1}",
                text(kind, most).0.len(),
                ms(times.new),
                ms(times.line),
                ms(times.least)
            );
        }
    }
    Ok(())
}
