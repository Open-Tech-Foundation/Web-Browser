//! What the values of properties are, once computed.
//!
//! Each kind has one function that reads it. It both tells whether a value is valid,
//! when a style sheet is read, and computes it, when an element is known. So the two
//! never disagree.

mod color;
mod display;
mod font;
mod grid;
mod image;
mod keywords;
mod number;
mod size;
mod text;

pub use color::{Color, ColorSpace};
pub use display::{Display, Inside, Outside, TablePart};
pub use font::{Families, Family, Generic, LineHeight, Slant};
pub use grid::{Area, Areas, AutoFlow, AutoTracks, Breadth, GridLine, Name};
pub use grid::{Repeat, TrackList, TrackPart, TrackSize};
pub use image::{BackgroundRepeat, BackgroundSize, Edge, Ending, Gradient, GradientShape};
pub use image::{Image, List, Radius, Shadow, Shadows, Stop};
pub use keywords::*;
pub use number::{Calculation, LengthPercentage, Number, Percentage, Pixels};
pub use size::{AspectRatio, AutoLength, Gap, Size, Spacing, ZIndex};
pub use text::{Case, LetterSpacing, ListStyleType, TabSize, TextIndent, TextTransform};

pub(crate) use color::color;
pub(crate) use display::display;
pub(crate) use font::{
    families, font_size, font_weight, line_height, slant, stretch, stretch_word,
};
pub(crate) use grid::{areas, auto_flow, auto_tracks, grid_line, is_names, is_plain_tracks};
pub(crate) use grid::{track_list, track_size};
pub(crate) use image::{background_repeat, background_size, edge_across, edge_down, image, list};
pub(crate) use image::{parts, places, radius, shadows, up_to_four};
pub(crate) use keywords::{align_content, align_items, align_self, baseline_shift};
pub(crate) use keywords::{justify_content, justify_items, justify_self, keyword};
pub(crate) use number::{alpha, integer, length, length_percentage, number};
pub(crate) use size::{aspect_ratio, auto_length, border_spacing, border_width, flex_basis, gap};
pub(crate) use size::{max_size, min_size, padding, size, z_index};
pub(crate) use text::word_spacing;
pub(crate) use text::{letter_spacing, list_style_type, tab_size, text_indent, text_transform};

use otf_browser_css::{FontSizes, TokenKind, Units, Value, Values};

/// What is known of an element while its values are read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reader {
    pub(crate) units: Units,
    /// The size and weight of the parent's font.
    pub(crate) parent_size: f64,
    pub(crate) parent_weight: f64,
    pub(crate) pixel_ratio: f64,
}

impl Reader {
    /// For when only whether a value is valid matters.
    pub(crate) fn any() -> Self {
        let font = FontSizes::assumed(16.0);
        Self {
            units: Units {
                font,
                root_font: font,
                width: 800.0,
                height: 600.0,
            },
            parent_size: 16.0,
            parent_weight: 400.0,
            pixel_ratio: 1.0,
        }
    }
}

/// A function that takes a value from the front of some.
pub(crate) type Read<T> = fn(&mut Values<'_>, &Reader) -> Option<T>;

/// Takes a value if there is one of this kind, and otherwise nothing.
pub(crate) fn optional<T>(values: &mut Values<'_>, reader: &Reader, read: Read<T>) -> Option<T> {
    let mut rest = values.clone();
    let value = read(&mut rest, reader)?;
    *values = rest;
    Some(value)
}

/// Reads a value that must be all there is.
pub(crate) fn whole<T>(values: &Values<'_>, reader: &Reader, read: Read<T>) -> Option<T> {
    let mut rest = values.clone();
    let value = read(&mut rest, reader)?;
    rest.skip_whitespace();
    rest.is_empty().then_some(value)
}

/// Takes a word.
fn word<'a>(values: &mut Values<'a>) -> Option<&'a str> {
    values.take_one()?.as_word()
}

/// Takes this word, if it is next.
fn eat_word(values: &mut Values<'_>, wanted: &str) -> bool {
    let mut rest = values.clone();
    let is = word(&mut rest).is_some_and(|word| word.eq_ignore_ascii_case(wanted));
    if is {
        *values = rest;
    }
    is
}

/// Takes this sign, if it is next.
fn eat_sign(values: &mut Values<'_>, sign: char) -> bool {
    let mut rest = values.clone();
    rest.skip_whitespace();
    let is = matches!(rest.next(), Some(Value::Token(TokenKind::Delim(next))) if *next == sign);
    if is {
        *values = rest;
    }
    is
}
