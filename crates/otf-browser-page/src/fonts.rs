//! Text for the layout, shaped and broken into lines by OTF Fonts.

use std::sync::Arc;

use otf_2d_engine_scene::{FontIdentity, FontRef};
use otf_browser_css::FontSizes;
use otf_browser_layout::Length;
use otf_browser_layout::text::{
    Glyph, Line, LineBox, MAX_TEXT, Metrics, Paragraph, PieceKind, Prepared, Run, TextError,
    TextMeasure,
};
use otf_browser_paint::Face;
use otf_browser_style::values::{
    self, Family, FontKerning, TabSize, TextAlign, TextAlignLast, TextDirection, TextWrapMode,
    UnicodeBidi, WhiteSpaceCollapse,
};
use otf_browser_style::{Computed, FontStyle};
use otf_fonts_core::{Font, Tag, Variations};
use otf_fonts_layout as set;
use otf_fonts_shape::{Direction, Feature, ShapeOptions, Shaper};

/// The most work of one call to Fonts, in its steps: about 100 KB of text in one paragraph
/// (D43). `examples/text_work.rs` measures how long that takes.
pub const TEXT_WORK: u64 = 1 << 17;

/// The least size that Fonts takes. Letters of size 0 get this one, and no room to speak
/// of.
const LEAST_SIZE: f32 = 1.0 / 1024.0;

const NO_KERNING: &[Feature] = &[Feature::new(Tag::new(b"kern"), 0)];

/// The fonts that a page has: those that come with the browser, and those
/// [added](Self::add) for the names that a page gives them.
#[derive(Debug)]
pub struct Fonts {
    /// What is used for whatever the others do not have.
    all: Stack,
    /// Added ones, each followed by all of those.
    named: Vec<(Box<str>, Stack)>,
}

/// Fonts in the order in which they are tried for each letter.
#[derive(Debug)]
struct Stack {
    shapers: Vec<Shaper>,
    /// How wide `0` is in the first one, and `水` in the first that has it, for a size of 1.
    zero: f64,
    ideograph: f64,
}

impl Stack {
    fn new(shapers: Vec<Shaper>) -> Self {
        // Large, so that nothing is lost when it is divided again.
        const SIZE: f32 = 1024.0;
        let width = |shaper: &Shaper, letter: &str| {
            let glyphs = shaper.shape(letter, &ShapeOptions::new(SIZE)).ok()?;
            let width: f32 = glyphs.iter().map(|glyph| glyph.x_advance).sum();
            Some(f64::from(width / SIZE))
        };
        let first = shapers.first().filter(|shaper| shaper.covers('0'));
        let zero = first.and_then(|shaper| width(shaper, "0"));
        let mut with_ideograph = shapers.iter().filter(|shaper| shaper.covers('水'));
        let ideograph = with_ideograph.find_map(|shaper| width(shaper, "水"));
        Self {
            shapers,
            zero: zero.unwrap_or(0.5),
            ideograph: ideograph.unwrap_or(1.0),
        }
    }
}

/// How many names of a `font-family` count. Each piece of text looks through them.
const MAX_FAMILIES: usize = 64;

impl Fonts {
    /// The fonts that come with the browser.
    #[must_use]
    pub fn bundled() -> Self {
        let fonts = otf_fonts_bundled::FONTS.iter();
        let stack = fonts.filter_map(|font| {
            let font = Font::from_bytes(Arc::from(font.data), 0).ok()?;
            Shaper::new(&font, &Variations::new()).ok()
        });
        Self {
            all: Stack::new(stack.collect()),
            named: Vec::new(),
        }
    }

    /// Adds a font file under a name for `font-family`. False if it is no font that can be
    /// used.
    pub fn add(&mut self, name: &str, file: &[u8]) -> bool {
        let shaper = Font::from_bytes(Arc::from(file), 0)
            .ok()
            .and_then(|font| Shaper::new(&font, &Variations::new()).ok());
        let is_font = shaper.is_some();
        if let Some(shaper) = shaper {
            let stack = std::iter::once(shaper).chain(self.all.shapers.iter().cloned());
            self.named.push((name.into(), Stack::new(stack.collect())));
        }
        is_font
    }

    /// All fonts, in the order of their handles in a scene.
    #[must_use]
    pub fn files(&self) -> Vec<Font> {
        let added = self
            .named
            .iter()
            .filter_map(|(_, stack)| stack.shapers.first());
        let all = self.all.shapers.iter().chain(added);
        all.map(|shaper| shaper.font().clone()).collect()
    }

    /// The font of a style that has a number in the text of the layout.
    #[must_use]
    pub fn face(&self, style: &Computed, number: u32) -> Option<Face> {
        let stack = self.stack(&style.font);
        let number = usize::try_from(number).ok()?;
        let font = stack.shapers.get(number)?.font();
        // An added one comes before those that all have.
        let added = self
            .named
            .iter()
            .position(|(_, named)| std::ptr::eq(named, stack));
        let handle = match (added, number.checked_sub(1)) {
            (None, _) => number,
            (Some(_), Some(shared)) => shared,
            (Some(added), None) => self.all.shapers.len().checked_add(added)?,
        };
        Some(Face {
            font: FontRef::new(u32::try_from(handle).ok()?),
            identity: FontIdentity::new(font.fingerprint(), font.index()),
            size: size(style),
        })
    }

    /// The fonts for a style, in the order in which they are tried for each letter.
    fn stack(&self, font: &FontStyle) -> &Stack {
        let named = font
            .families
            .0
            .iter()
            .take(MAX_FAMILIES)
            .find_map(|family| match family {
                Family::Named(name) => {
                    let mut added = self.named.iter();
                    let found = added.find(|(added, _)| added.eq_ignore_ascii_case(name));
                    Some(&found?.1)
                }
                Family::Generic(_) => None,
            });
        named.unwrap_or(&self.all)
    }

    /// The sizes of the first font of a style, for `ex`, `ch` and the like.
    #[must_use]
    pub fn sizes(&self, font: &FontStyle) -> FontSizes {
        let stack = self.stack(font);
        let size = font.size.0;
        let assumed = FontSizes::assumed(size);
        let first = stack.shapers.first().map(|shaper| shaper.font());
        let metrics = first.and_then(|first| first.metrics(font_size(font)).ok());
        let whole = first.map(|first| set::WholePixelMetrics::new(first, font_size(font)));
        let or = |given: Option<f32>, other: f64| given.map_or(other, f64::from);
        FontSizes {
            size,
            x_height: or(metrics.as_ref().and_then(|m| m.x_height), assumed.x_height),
            cap_height: or(
                metrics.as_ref().and_then(|m| m.cap_height),
                assumed.cap_height,
            ),
            zero_width: size * stack.zero,
            ideograph_width: size * stack.ideograph,
            line_height: or(
                whole.map(|m| m.ascent + m.descent + m.line_gap),
                assumed.line_height,
            ),
        }
    }

    fn style(&self, style: &Computed) -> set::Style<'_> {
        let size = size(style);
        let spacing = style.text.letter_spacing.0.resolve(f64::from(size));
        let features = match style.font.kerning {
            FontKerning::None => NO_KERNING,
            _ => &[],
        };
        let text = &style.text;
        let (word_break, breaks_words) = match text.word_break {
            values::WordBreak::Normal => (set::WordBreak::Normal, false),
            values::WordBreak::BreakAll => (set::WordBreak::BreakAll, false),
            values::WordBreak::KeepAll => (set::WordBreak::KeepAll, false),
            values::WordBreak::BreakWord => (set::WordBreak::Normal, true),
        };
        let overflow_wrap = match text.overflow_wrap {
            _ if breaks_words => set::OverflowWrap::Anywhere,
            values::OverflowWrap::Normal => set::OverflowWrap::Normal,
            values::OverflowWrap::BreakWord => set::OverflowWrap::BreakWord,
            values::OverflowWrap::Anywhere => set::OverflowWrap::Anywhere,
        };
        set::Style::new(&self.stack(&style.font).shapers, size)
            .line_height(line_height(style))
            .letter_spacing(narrow(spacing))
            .word_spacing(narrow(style.text.word_spacing.resolve(f64::from(size))))
            .white_space(white_space(style))
            .word_break(word_break)
            .overflow_wrap(overflow_wrap)
            .features(features)
    }
}

fn white_space(style: &Computed) -> set::WhiteSpace {
    let wraps = style.text.wrap == TextWrapMode::Wrap;
    match style.text.white_space {
        WhiteSpaceCollapse::Collapse | WhiteSpaceCollapse::PreserveBreaks if wraps => {
            set::WhiteSpace::Normal
        }
        WhiteSpaceCollapse::Collapse | WhiteSpaceCollapse::PreserveBreaks => {
            set::WhiteSpace::NoWrap
        }
        WhiteSpaceCollapse::Preserve if wraps => set::WhiteSpace::PreWrap,
        WhiteSpaceCollapse::BreakSpaces if wraps => set::WhiteSpace::BreakSpaces,
        WhiteSpaceCollapse::Preserve | WhiteSpaceCollapse::BreakSpaces => set::WhiteSpace::Pre,
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "Fonts has positions of 32 bits, which hold all of ours to 1/64 pixel up to 262,144"
)]
fn narrow(number: f64) -> f32 {
    number as f32
}

fn size(style: &Computed) -> f32 {
    font_size(&style.font)
}

fn font_size(font: &FontStyle) -> f32 {
    narrow(font.size.0).max(LEAST_SIZE)
}

fn line_height(style: &Computed) -> set::LineHeight {
    match style.font.line_height {
        values::LineHeight::Normal => set::LineHeight::Normal,
        values::LineHeight::Number(number) => set::LineHeight::Relative(narrow(number)),
        values::LineHeight::Length(length) => set::LineHeight::Fixed(narrow(length)),
    }
}

fn length(px: f32) -> Length {
    Length::from_px(f64::from(px))
}

fn px(length: Length) -> f32 {
    narrow(length.to_px())
}

impl TextMeasure for Fonts {
    fn metrics(&self, style: &Computed) -> Metrics {
        let first = self.stack(&style.font).shapers.first();
        let Some(font) = first.map(|shaper| shaper.font()) else {
            return Metrics::default();
        };
        let size = size(style);
        let x_height = font.metrics(size).ok().and_then(|own| own.x_height);
        let metrics = set::WholePixelMetrics::new(font, size);
        let (above, below) = metrics.leading(line_height(style));
        Metrics {
            ascent: length(metrics.ascent),
            descent: length(metrics.descent),
            x_height: length(x_height.unwrap_or(size / 2.0)),
            space_above: length(above),
            space_below: length(below),
        }
    }

    fn prepare<'a>(
        &'a self,
        paragraph: &Paragraph<'a>,
    ) -> Result<Box<dyn Prepared + 'a>, TextError> {
        let block = paragraph.style;
        let text = &block.text;
        let spans: Vec<set::Span<'a>> = (paragraph.pieces.iter())
            .map(|piece| {
                let range = piece.range.clone();
                match piece.kind {
                    PieceKind::Text {
                        style,
                        raise,
                        is_inserted,
                    } => {
                        let shift = set::BaselineShift::Length(px(raise));
                        set::Span::text(range, self.style(style).baseline_shift(shift))
                            .inserted_controls(is_inserted)
                    }
                    PieceKind::Object {
                        width,
                        ascent,
                        descent,
                    } => set::Span::atom(range, set::Atom::new(px(width), px(ascent), px(descent))),
                }
            })
            .collect();
        let edge = |[margin, border, padding]: [Length; 3]| {
            set::InlineEdge::new(px(margin), px(border), px(padding))
        };
        let boxes: Vec<set::InlineBox> = (paragraph.boxes.iter())
            .map(|inline| {
                let new = set::InlineBox::new(inline.range.clone())
                    .edges(edge(inline.start), edge(inline.end))
                    .direction(direction_of(inline.style))
                    .white_space(white_space(inline.style));
                match inline.inside {
                    Some(index) if inline.range.is_empty() => new.inside(index),
                    _ => new,
                }
            })
            .collect();

        let size = size(block);
        let mut shape = ShapeOptions::new(size).direction(direction_of(block));
        if block.boxes.unicode_bidi == UnicodeBidi::Plaintext {
            // The first letter that has one tells it, for each paragraph.
            shape.direction = None;
        }
        shape.max_len = MAX_TEXT;
        let mut options = set::LayoutOptions::new(size)
            .line_height(line_height(block))
            .align(align(text.align))
            .whole_pixels(true)
            .indent(px(paragraph.indent))
            .shape(shape);
        options.white_space = white_space(block);
        options.max_work = TEXT_WORK;
        if text.align_last != TextAlignLast::Auto {
            options.align_last = Some(align(text.last_line()));
        }
        if let TabSize::Spaces(spaces) = text.tab_size {
            options.tab_size = narrow(spaces);
        }
        let prepared =
            set::Paragraph::new(paragraph.text, &self.style(block), &spans, &boxes, &options);
        Ok(Box::new(Shaped(prepared.map_err(|e| why(&e))?)))
    }
}

fn direction_of(style: &Computed) -> Direction {
    match style.direction.direction {
        TextDirection::Ltr => Direction::LeftToRight,
        TextDirection::Rtl => Direction::RightToLeft,
    }
}

fn align(align: TextAlign) -> set::Align {
    match align {
        TextAlign::Start | TextAlign::MatchParent => set::Align::Start,
        TextAlign::End => set::Align::End,
        TextAlign::Left => set::Align::Left,
        TextAlign::Right => set::Align::Right,
        TextAlign::Center => set::Align::Center,
        TextAlign::Justify => set::Align::Justify,
    }
}

fn why(error: &set::Error) -> TextError {
    match error {
        set::Error::TooMuchWork { .. } => TextError::TooMuchWork,
        _ => TextError::Unusable,
    }
}

/// A paragraph with its text shaped.
struct Shaped<'a>(set::Paragraph<'a>);

impl Prepared for Shaped<'_> {
    fn least_width(&self) -> Result<Length, TextError> {
        let width = self.0.min_content_width().map_err(|e| why(&e))?;
        Ok(Length::to_hold(width.into()))
    }

    fn line(&self, at: usize, x: Length, width: Length) -> Result<Option<Line>, TextError> {
        let most = px(width);
        let options = set::LineOptions::new(most).at(px(x), 0.0);
        let Some(laid) = self.0.line(at, &options).map_err(|e| why(&e))? else {
            return Ok(None);
        };
        let set::Line {
            runs,
            atoms,
            boxes,
            x,
            width,
            baseline,
            height,
            ..
        } = laid.line;
        // The words of a justified line fill it, but the sum of them can be a little more.
        let width = if width < most + 1.0 / 64.0 {
            width.min(most)
        } else {
            width
        };
        let runs = runs.into_iter().filter_map(|run| {
            let left = run.glyphs.iter().map(|g| g.x).reduce(f32::min)?;
            let width: f32 = run.glyphs.iter().map(|g| g.advance).sum();
            let glyphs = run.glyphs.iter().map(|glyph| Glyph {
                id: glyph.id.to_u32(),
                byte: usize::try_from(glyph.cluster).unwrap_or(usize::MAX),
                x: length(glyph.x),
                y: length(glyph.y),
                advance: length(glyph.advance),
            });
            Some(Run {
                piece: run.span?,
                x: length(left),
                width: length(width),
                baseline: length(run.baseline),
                is_rtl: run.level % 2 == 1,
                font: u32::try_from(run.font).ok()?,
                glyphs: glyphs.collect(),
            })
        });
        Ok(Some(Line {
            next: laid.next,
            x: length(x),
            width: Length::to_hold(width.into()),
            height: length(height),
            baseline: length(baseline),
            runs: runs.collect(),
            objects: atoms
                .iter()
                .map(|atom| (atom.span, length(atom.x)))
                .collect(),
            boxes: boxes
                .iter()
                .map(|fragment| {
                    let border = fragment.border_box();
                    LineBox {
                        index: fragment.index,
                        left: length(border.start),
                        right: length(border.end),
                        ends_left: fragment.left.is_some(),
                        ends_right: fragment.right.is_some(),
                    }
                })
                .collect(),
        }))
    }
}
