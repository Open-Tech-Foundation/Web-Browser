//! The page process: it runs the engines, in order, and knows no rule of HTML, CSS
//! or layout itself.
//!
//! So far it joins two of them: the parser of `otf-browser-html` builds the
//! document of `otf-browser-dom`.
//!
//! ```
//! use otf_browser_page::parse_document;
//!
//! let document = parse_document("<title>Hello</title><p>world")?;
//! assert_eq!(document.descendants(document.root()).count(), 7);
//! # Ok::<(), otf_browser_html::LimitReached>(())
//! ```

#![forbid(unsafe_code)]

mod dom_sink;

pub use dom_sink::DomSink;

use otf_browser_dom::Document;
use otf_browser_html::{LimitReached, Options, Parser};

/// How many nodes a document may have, those not in the tree included.
pub const MAX_NODES: usize = 1_000_000;

/// Parses a whole document, without scripts.
///
/// # Errors
///
/// [`LimitReached`].
pub fn parse_document(html: &str) -> Result<Document, LimitReached> {
    let sink = DomSink::new(Document::new(MAX_NODES));
    let mut parser = Parser::new(sink, Options::default());
    parser.push(html);
    parser.finish();
    parser.run(usize::MAX)?;
    Ok(parser.into_sink().into_document())
}
