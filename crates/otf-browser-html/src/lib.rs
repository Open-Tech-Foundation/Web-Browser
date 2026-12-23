//! HTML parsing, by the
//! [HTML Standard](https://html.spec.whatwg.org/multipage/parsing.html),
//! including its error recovery: every input is a document, and none is an error.
//!
//! A [`Parser`] turns text into a tree, which it builds through a [`TreeSink`], so
//! it does not know what the tree is made of. The first half of the work is the
//! [`Tokenizer`]: text to tags, text and comments.
//!
//! It does no I/O and knows nothing of processes. Input arrives in pieces of any
//! size, and how it is cut never changes the result.
//!
//! ```
//! use otf_browser_html::{Token, Tokenizer};
//!
//! let mut tokenizer = Tokenizer::new();
//! tokenizer.push("<p>Fish &amp; ch");
//! tokenizer.push("ips");
//! tokenizer.finish();
//!
//! let mut text = String::new();
//! while let Some(token) = tokenizer.next_token() {
//!     if let Token::Text(piece) = token {
//!         text.push_str(&piece);
//!     }
//! }
//! assert_eq!(text, "Fish & chips");
//! ```

#![forbid(unsafe_code)]

mod character_reference;
mod entities;
mod error;
mod foreign;
mod input;
mod parser;
mod shape;
mod sink;
mod token;
mod tokenizer;
mod tree_builder;

pub use error::{ErrorCode, ParseError};
pub use parser::{Context, Options, Parser, Progress};
pub use sink::{LimitReached, Namespace, TreeSink};
pub use token::{Attribute, AttributeNamespace, Doctype, Tag, Token};
pub use tokenizer::{Mode, Tokenizer};
