use std::num::NonZeroU32;

/// Names a node of one [`Document`](crate::Document).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId {
    pub(crate) index: u32,
    /// How often the place has been used. A freed node's never comes back.
    pub(crate) generation: NonZeroU32,
}

/// What a node is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeData {
    /// The document itself, at the root.
    Document,
    /// Nodes without a parent of their own, such as a template's contents.
    Fragment,
    /// A document type declaration.
    Doctype {
        /// Its name.
        name: String,
        /// Its public identifier, or nothing.
        public_id: String,
        /// Its system identifier, or nothing.
        system_id: String,
    },
    /// An element.
    Element(Element),
    /// Text.
    Text(String),
    /// A comment.
    Comment(String),
    /// A processing instruction.
    ProcessingInstruction {
        /// What it is for.
        target: String,
        /// What it says.
        data: String,
    },
}

/// The languages an element can belong to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Namespace {
    /// HTML.
    #[default]
    Html,
    /// SVG.
    Svg,
    /// MathML.
    MathMl,
}

/// An element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    /// The language it belongs to.
    pub namespace: Namespace,
    /// Its name.
    pub name: String,
    /// Its attributes, in order. No two have the same name and namespace.
    pub attributes: Vec<Attribute>,
    /// Where the contents of a `<template>` are: in a
    /// [`Fragment`](NodeData::Fragment), apart from the document.
    pub template_contents: Option<NodeId>,
}

impl Element {
    /// An HTML element without attributes.
    #[must_use]
    pub fn html(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    /// Whether it is the HTML element of this name.
    #[must_use]
    pub fn is_html(&self, name: &str) -> bool {
        self.namespace == Namespace::Html && self.name == name
    }

    /// The value of an attribute without a namespace.
    #[must_use]
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|a| a.namespace == AttributeNamespace::None && a.name == name)
            .map(|a| a.value.as_str())
    }
}

/// The namespaces an attribute can have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AttributeNamespace {
    /// None, as nearly all.
    #[default]
    None,
    /// `xlink:`.
    XLink,
    /// `xml:`.
    Xml,
    /// `xmlns` and `xmlns:`.
    Xmlns,
}

/// An attribute of an element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attribute {
    /// Its namespace.
    pub namespace: AttributeNamespace,
    /// Its name, without a prefix.
    pub name: String,
    /// Its value.
    pub value: String,
}
