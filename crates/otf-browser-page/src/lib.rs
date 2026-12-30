//! The page process: it runs the engines, in order, and knows no rule of HTML, CSS
//! or layout itself.
//!
//! So far: the parser of `otf-browser-html` builds the document of `otf-browser-dom`,
//! `otf-browser-style` gives each element a [style](style_all), and
//! `otf-browser-layout` takes both, and is told what is [`special`]. It measures text
//! with [`Fonts`]. An [`OpenPage`] does all of it, and [`Frames`] lets it do so on threads
//! of its own, so that a window never waits for a page.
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
mod frames;
mod open;

pub use dom_sink::DomSink;
pub use fonts::{Fonts, TEXT_WORK};
pub use frames::{Frames, Picture};
pub use open::{Drawing, OpenPage, PageError, PageView};

use std::collections::HashMap;

use otf_browser_dom::{Document, NodeId};
use otf_browser_html::{LimitReached, Options, Parser};
use otf_browser_layout::Special;
use otf_browser_style::values::{Color, Display, Overflow};
use otf_browser_style::{Cascade, FontStyle, Page, PageState, Rules, Style};

/// How many nodes a document may have, those not in the tree included.
pub const MAX_NODES: usize = 1_000_000;

/// How much work the styles of a page may be, for [`style_all`]. A page that takes all of
/// it has made us work for some seconds.
pub const STYLE_WORK: u64 = 600_000_000;

/// The same for each time that a page is laid out, for [`run`](otf_browser_layout::Layout::run).
pub const LAYOUT_WORK: u64 = 3_000_000;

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

/// The style of every element. `work` is how much may be done for all.
///
/// # Errors
///
/// [`LimitReached`](otf_browser_style::LimitReached).
pub fn style_all(
    document: &Document,
    state: &PageState,
    rules: &Rules<'_>,
    fonts: &Fonts,
    work: u64,
) -> Result<HashMap<NodeId, Style>, otf_browser_style::LimitReached> {
    let page = Page::new(document, state);
    let measure = |font: &FontStyle| fonts.sizes(font);
    let mut cascade = Cascade::new(rules, work).with_fonts(&measure);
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

/// The element whose `overflow` is that of the window, and not its own: the root element,
/// or the body if that says nothing.
#[must_use]
pub fn scrolls_window<'s>(
    document: &Document,
    style: impl Fn(NodeId) -> Option<&'s Style>,
) -> Option<NodeId> {
    let says = |node: &NodeId| {
        let boxes = style(*node).map(|style| &style.computed.boxes);
        boxes.is_some_and(|boxes| {
            !matches!(boxes.display, Display::None | Display::Contents)
                && (boxes.overflow_x, boxes.overflow_y) != (Overflow::Visible, Overflow::Visible)
        })
    };
    let (root, body) = root_and_body(document)?;
    [Some(root), body].into_iter().flatten().find(says)
}

/// The element whose background is that of the whole page: the root element, or the body if
/// that has none.
#[must_use]
pub fn canvas<'s>(
    document: &Document,
    style: impl Fn(NodeId) -> Option<&'s Style>,
) -> Option<NodeId> {
    let (root, body) = root_and_body(document)?;
    let has_one = |node: &NodeId| {
        style(*node)
            .is_some_and(|style| style.computed.paint.background_color != Color::TRANSPARENT)
    };
    if has_one(&root) { Some(root) } else { body }
}

/// The root element, and the body of an HTML page.
fn root_and_body(document: &Document) -> Option<(NodeId, Option<NodeId>)> {
    let is = |node: &NodeId, name| document.element(*node).is_some_and(|e| e.is_html(name));
    let mut top = document.children(document.root());
    let root = top.find(|node| document.element(*node).is_some())?;
    let mut inside = document.children(root).filter(|_| is(&root, "html"));
    Some((root, inside.find(|node| is(node, "body"))))
}

/// What an element is for the layout, if it is not laid out as its style alone says.
#[must_use]
pub fn special(document: &Document, node: NodeId) -> Option<Special> {
    let element = document.element(node)?;
    let number = |name: &str| element.attribute(name).and_then(whole_number);
    if element.is_html("br") {
        Some(Special::LineBreak)
    } else if element.is_html("td") || element.is_html("th") {
        // None at all is one column, but all the rows that follow.
        let columns = number("colspan").filter(|columns| *columns > 0);
        let columns = columns.map_or(1, |columns| columns.min(1000));
        let rows = number("rowspan").map_or(1, |rows| rows.min(65534));
        ((columns, rows) != (1, 1)).then_some(Special::Cell { columns, rows })
    } else if element.is_html("col") || element.is_html("colgroup") {
        let columns = number("span").filter(|columns| *columns > 0);
        let columns = columns.map_or(1, |columns| columns.min(1000));
        (columns != 1).then_some(Special::Columns(columns))
    } else {
        None
    }
}

/// HTML §2.3.4.2: a number at the beginning of an attribute.
fn whole_number(value: &str) -> Option<u32> {
    let value = value.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let value = value.strip_prefix('+').unwrap_or(value);
    let end = value.find(|c: char| !c.is_ascii_digit());
    let digits = value.get(..end.unwrap_or(value.len()))?;
    if digits.is_empty() {
        return None;
    }
    // What is too large is as good as the largest one.
    Some(digits.parse().unwrap_or(u32::MAX))
}
