//! Works out the style of each element of a page.
//!
//! An [`ElementRef`] answers what selectors ask, from the document. [`StyleSheet`]s
//! are read once; [`Rules`] are those that count on a device; and a [`Cascade`] tells
//! which of them win for an element, with each `var()` replaced, and what the values
//! come to: a [`Computed`] for each element.
//!
//! So far there are the properties that layout needs, and few of those that only
//! drawing does.
//!
//! It does no I/O.

#![forbid(unsafe_code)]

mod cascade;
mod declaration;
mod direction;
mod element;
mod property;
mod rules;
mod sheet;
mod shorthand;
mod state;
pub mod values;

pub use cascade::{Cascade, CustomProperties, LimitReached, MeasureFont, Style, Value};
pub use element::{ElementRef, Page, PageState};
pub use property::{
    AreaStyle, BorderBoxStyle, BoxStyle, Computed, DirectionStyle, FlexStyle, FontStyle, GridStyle,
    Impact, PaintStyle, Property, TextStyle,
};
pub use rules::Rules;
pub use sheet::{Origin, StyleSheet};
