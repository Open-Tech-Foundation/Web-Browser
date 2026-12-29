//! What the layout asks of text. The page process answers it, as it has the fonts.
//!
//! All positions are from the left of the block and the top of the line.

use std::ops::Range;

use otf_browser_style::Computed;

use crate::Length;

/// Stands for a box in the text of a paragraph.
pub const OBJECT: char = '\u{fffc}';

/// The longest text of a paragraph, in bytes. Laying out a longer one is too much work.
pub const MAX_TEXT: usize = 1 << 22;

/// Shapes and measures text.
pub trait TextMeasure {
    /// The height of the first font of a style.
    fn metrics(&self, style: &Computed) -> Metrics;

    /// Does all for a paragraph that does not depend on the width of its lines.
    ///
    /// # Errors
    ///
    /// [`TextError`].
    fn prepare<'a>(
        &'a self,
        paragraph: &Paragraph<'a>,
    ) -> Result<Box<dyn Prepared + 'a>, TextError>;
}

/// Why text was not laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextError {
    /// It takes more work than one call may. That ends the layout of the page, with
    /// [`LimitReached::Work`](crate::LimitReached::Work).
    TooMuchWork,
    /// It cannot be laid out, so there are no lines.
    Unusable,
}

/// A paragraph that can be laid out line by line.
pub trait Prepared {
    /// The least width that it fits in, the indent included.
    ///
    /// # Errors
    ///
    /// [`TextError`].
    fn least_width(&self) -> Result<Length, TextError>;

    /// The line that begins at a byte of the text, in some width that begins at `x`.
    /// There is none at the end of the text. This changes nothing, so a line can be
    /// tried.
    ///
    /// # Errors
    ///
    /// [`TextError`].
    fn line(&self, at: usize, x: Length, width: Length) -> Result<Option<Line>, TextError>;
}

/// How high a font is, and a line of it, in the style that was asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    /// Above the baseline.
    pub ascent: Length,
    /// Below the baseline.
    pub descent: Length,
    /// The height of a small letter.
    pub x_height: Length,
    /// What the line height adds above that, which can be less than nothing.
    pub space_above: Length,
    /// The same below.
    pub space_below: Length,
}

impl Metrics {
    /// How far text reaches above and below the baseline with the space for its line
    /// height: §10.8.1.
    pub(crate) fn in_line(&self) -> (Length, Length) {
        (
            self.ascent + self.space_above,
            self.descent + self.space_below,
        )
    }
}

/// Text to lay out, and what stands in it.
#[derive(Clone, Debug)]
pub struct Paragraph<'a> {
    /// All of it. A line ends after each `\n`, and [`OBJECT`] stands for each box.
    pub text: &'a str,
    /// The style of the block that it is in.
    pub style: &'a Computed,
    /// How far the first line is moved in.
    pub indent: Length,
    /// What the text consists of, without gaps.
    pub pieces: Vec<Piece<'a>>,
    /// The inline boxes, those around others first.
    pub boxes: Vec<InlineBox<'a>>,
}

/// A part of a paragraph.
#[derive(Clone, Debug)]
pub struct Piece<'a> {
    /// Its bytes in the text.
    pub range: Range<usize>,
    /// What it is.
    pub kind: PieceKind<'a>,
}

/// What a part of a paragraph is.
#[derive(Clone, Copy, Debug)]
pub enum PieceKind<'a> {
    /// Text.
    Text {
        /// Its style.
        style: &'a Computed,
        /// How far it is above the baseline of the block.
        raise: Length,
        /// Whether these are characters that only stand for `unicode-bidi`, and are not in
        /// the document.
        is_inserted: bool,
    },
    /// A box that stands in the line like a letter.
    Object {
        /// Its width.
        width: Length,
        /// How far it reaches above the baseline of the block.
        ascent: Length,
        /// How far it reaches below that.
        descent: Length,
    },
}

/// An inline box in a paragraph.
#[derive(Clone, Debug)]
pub struct InlineBox<'a> {
    /// Its own style.
    pub style: &'a Computed,
    /// Which one it is directly in.
    pub inside: Option<usize>,
    /// What is in it. That may be nothing.
    pub range: Range<usize>,
    /// Its margin, border and padding on the side where text begins in its own direction.
    pub start: [Length; 3],
    /// The same on the other side.
    pub end: [Length; 3],
}

/// A line of a paragraph.
#[derive(Clone, Debug, Default)]
pub struct Line {
    /// Where the next one begins.
    pub next: usize,
    /// The left edge of what is in it.
    pub x: Length,
    /// How wide that is, without spaces at its end and without the indent.
    pub width: Length,
    /// Its height.
    pub height: Length,
    /// The baseline of the block in it.
    pub baseline: Length,
    /// The text in it.
    pub runs: Vec<Run>,
    /// The boxes in it that stand like letters: the number of the piece, and the left
    /// edge.
    pub objects: Vec<(usize, Length)>,
    /// The inline boxes in it, outer ones first.
    pub boxes: Vec<LineBox>,
}

/// A piece of an inline box in a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineBox {
    /// The number of the box.
    pub index: usize,
    /// Its left edge, border included.
    pub left: Length,
    /// Its right edge.
    pub right: Length,
    /// Whether the box ends on the left. If not, it goes on in another line or piece, and
    /// has no border there.
    pub ends_left: bool,
    /// Whether it ends on the right.
    pub ends_right: bool,
}

/// Text in a line, all in one font and one direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// The number of the piece that it is from.
    pub piece: usize,
    /// Its left edge.
    pub x: Length,
    /// Its width.
    pub width: Length,
    /// The baseline that it stands on.
    pub baseline: Length,
    /// Whether it is read from right to left.
    pub is_rtl: bool,
    /// Which of the fonts of its style it is in.
    pub font: u32,
    /// The glyphs, from left to right.
    pub glyphs: Vec<Glyph>,
}

/// A shape of a font, in a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    /// Its number in the font.
    pub id: u32,
    /// The byte of the text that it is for.
    pub byte: usize,
    /// Where it begins, from the left.
    pub x: Length,
    /// Where its baseline is.
    pub y: Length,
    /// How much room it takes.
    pub advance: Length,
}
