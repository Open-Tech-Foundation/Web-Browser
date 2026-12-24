//! Reads CSS, matches its selectors and answers its media queries.
//!
//! [`Source`] turns text into tokens, once. All else are views of those: the
//! [rules](Values::rules) of a style sheet, the [contents](Values::contents) of a
//! block, the [values](Values) of a declaration. A view is made when it is asked
//! for, so blocks inside blocks need no recursion here, and a rule that nobody
//! wants costs nothing.
//!
//! A [`SelectorList`] tells which elements a rule is for. It asks them through
//! [`Element`], so it does not know what a document is made of.
//!
//! A [`Device`] answers media queries, mostly with what is the same for every user.
//!
//! Which properties and at-rules there are, and which rule wins, is not known here.
//! It does no I/O.
//!
//! ```
//! use otf_browser_css::{Content, Rule, Source};
//!
//! let source = Source::new("p { color: green !important }");
//! let Some(Rule::Qualified(rule)) = source.values().rules().next() else {
//!     panic!("a rule");
//! };
//! assert_eq!(rule.prelude.text(), "p ");
//! let Some(Content::Declaration(color)) = rule.block.contents().next() else {
//!     panic!("a declaration");
//! };
//! assert_eq!((color.name, color.value.text()), ("color", "green"));
//! assert!(color.important);
//! ```

#![forbid(unsafe_code)]

mod condition;
mod matching;
mod math;
mod media;
mod nth;
mod selector;
mod selector_parser;
mod syntax;
mod token;
mod tokenizer;
mod values;
mod variables;

pub use matching::{Context, Element};
pub use math::{Amount, FontSizes, Kind, Percent, Units};
pub use media::{Contrast, Device, MediaAnswer};
pub use nth::Nth;
pub use selector::{
    Direction, Key, Parent, PseudoElement, Selector, SelectorList, Specificity, State,
};
pub use syntax::{
    AtRule, Content, Contents, Declaration, Declarations, QualifiedRule, Rule, Rules,
};
pub use token::{Bracket, Number, Token, TokenKind};
pub use values::{Source, Value, Values};
pub use variables::{Lookup, Span};
