//! Reads CSS, by the CSS Syntax Module.
//!
//! [`Source`] turns text into tokens, once. All else are views of those: the
//! [rules](Values::rules) of a style sheet, the [contents](Values::contents) of a
//! block, the [values](Values) of a declaration. A view is made when it is asked
//! for, so blocks inside blocks need no recursion here, and a rule that nobody
//! wants costs nothing.
//!
//! This is syntax only: which properties, selectors and at-rules there are is for
//! those who read the values. It does no I/O.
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

mod nth;
mod syntax;
mod token;
mod tokenizer;
mod values;

pub use nth::Nth;
pub use syntax::{
    AtRule, Content, Contents, Declaration, Declarations, QualifiedRule, Rule, Rules,
};
pub use token::{Bracket, Number, Token, TokenKind};
pub use values::{Source, Value, Values};
