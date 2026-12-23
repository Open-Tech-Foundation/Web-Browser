//! Works out the style of each element of a page.
//!
//! So far it is where selectors meet the document: an [`ElementRef`] answers what
//! `otf-browser-css` asks, from `otf-browser-dom`. The cascade comes next.
//!
//! It does no I/O.

#![forbid(unsafe_code)]

mod direction;
mod element;
mod state;

pub use element::{ElementRef, Page, PageState};
