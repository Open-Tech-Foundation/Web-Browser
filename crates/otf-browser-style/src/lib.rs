//! Works out the style of each element of a page.
//!
//! An [`ElementRef`] answers what selectors ask, from the document. [`StyleSheet`]s
//! are read once; [`Rules`] are those that count on a device; and a [`Cascade`] tells
//! which of them win for an element, with each `var()` replaced.
//!
//! So far, the values themselves are not looked into: any is taken as valid.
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
mod state;

pub use cascade::{Cascade, Cascaded, CustomProperties, Style, Value, WorkLimit};
pub use element::{ElementRef, Page, PageState};
pub use property::Property;
pub use rules::Rules;
pub use sheet::{Origin, StyleSheet};
