//! The page process: it runs the engines, in order, and knows no rule of HTML, CSS
//! or layout itself.
//!
//! So far: the parser of `otf-browser-html` builds the document of `otf-browser-dom`,
//! `otf-browser-style` gives each element a [style](style_all), and
//! `otf-browser-layout` takes both, and is told what is [`special`]. It measures text
//! with [`Fonts`].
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
mod fonts;

pub use dom_sink::DomSink;
pub use fonts::Fonts;

use std::collections::HashMap;

use otf_browser_dom::{Document, NodeId};
use otf_browser_html::{LimitReached, Options, Parser};
use otf_browser_layout::Special;
use otf_browser_style::{Cascade, Page, PageState, Rules, Style, WorkLimit};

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

/// The style of every element. `work` is how much may be done for each.
///
/// # Errors
///
/// [`WorkLimit`].
pub fn style_all(
    document: &Document,
    state: &PageState,
    rules: &Rules<'_>,
    work: u64,
) -> Result<HashMap<NodeId, Style>, WorkLimit> {
    let page = Page::new(document, state);
    let mut cascade = Cascade::new(rules, work);
    let mut styles: HashMap<NodeId, Style> = HashMap::new();
    for (node, _) in document.descendants(document.root()) {
        if let Some(element) = page.element(node) {
            let parent = document.parent(node).and_then(|parent| styles.get(&parent));
            let style = cascade.style(element, parent)?;
            styles.insert(node, style);
        }
    }
    Ok(styles)
}

/// What an element is for the layout, if it is not laid out as its style alone says.
#[must_use]
pub fn special(document: &Document, node: NodeId) -> Option<Special> {
    (document.element(node)?.is_html("br")).then_some(Special::LineBreak)
}
