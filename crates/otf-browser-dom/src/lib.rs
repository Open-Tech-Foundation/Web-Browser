//! The document: a tree of nodes, kept in one block of memory and named by small
//! handles.
//!
//! A [`NodeId`] is safe to keep for ever. Once its node is
//! [freed](Document::free), it names nothing, even if the space is used again.
//! Nothing here recurses, so a tree can be as deep as it likes.
//!
//! It knows nothing of parsing, styles or positions.
//!
//! ```
//! use otf_browser_dom::{Document, Element, NodeData};
//!
//! let mut document = Document::new(100);
//! let p = document.create(NodeData::Element(Element::html("p")))?;
//! document.append(p, document.root())?;
//! document.insert_text("Hello", p, None)?;
//! document.insert_text(", world", p, None)?;
//! assert_eq!(document.children(p).count(), 1);
//! # Ok::<(), otf_browser_dom::Error>(())
//! ```

#![forbid(unsafe_code)]

mod document;
mod node;

pub use document::{Children, Descendants, Document, Error};
pub use node::{Attribute, AttributeNamespace, Element, Namespace, NodeData, NodeId};
