//! Works out where each box of a page goes.
//!
//! A [`Layout`] holds the *boxes*: what there is to lay out, made from the document and
//! its styles, which come in through a [`Source`]. Running it gives *fragments*: where
//! everything is. A [`Fragment`] is never changed once it is made.
//!
//! Every kind of layout answers one question: what does this box come to, in this much
//! room? Answers are kept, so that after a [`Change`] only what it affects is laid out
//! again. The design is in `docs/ARCHITECTURE.md` §8.
//!
//! So far there are blocks, lines of text, images, and boxes that float or have a
//! `position`, flexboxes, grids and tables.
//! Shaping and measuring text is left to a [`TextMeasure`](text::TextMeasure).
//!
//! It knows no names of elements and no colours, and does no I/O.

#![forbid(unsafe_code)]

mod bidi;
mod block;
mod boxes;
mod build;
mod engine;
mod flex;
mod floats;
mod fragment;
mod grid;
mod grid_place;
mod grid_tracks;
mod length;
mod lines;
mod positioned;
mod replaced;
mod sizes;
mod table;
mod table_columns;
pub mod text;
mod white_space;

pub use boxes::{BoxId, BoxTree, LayoutBox, Natural, Source, Special};
pub use build::Change;
pub use engine::Layout;
pub use fragment::{Fragment, Placed};
pub use length::{Length, Point, Sides, Size};
pub use positioned::stick;

use std::fmt;

/// The page asks for more than it may.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitReached {
    /// More than 2,000,000 boxes.
    Boxes,
    /// More than 16,384 boxes inside each other.
    Depth,
    /// More work than was given.
    Work,
    /// The boxes and where they are take more than 1 GiB of memory.
    Memory,
}

impl fmt::Display for LimitReached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Boxes => "the page has too many boxes",
            Self::Depth => "the page has too many boxes inside each other",
            Self::Work => "the layout of the page takes too much work",
            Self::Memory => "the layout of the page takes too much memory",
        })
    }
}

impl std::error::Error for LimitReached {}
