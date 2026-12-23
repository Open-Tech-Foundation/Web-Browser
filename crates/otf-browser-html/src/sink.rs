use std::fmt;

use crate::token::Attribute;

/// The languages an element can belong to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Namespace {
    /// HTML.
    #[default]
    Html,
    /// SVG.
    Svg,
    /// MathML.
    MathMl,
}

/// A limit was reached. The page stops here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LimitReached {
    /// The document has as many nodes as it may.
    Nodes,
    /// Elements are inside each other as deep as they may be.
    Depth,
    /// An element has as many attributes, or the page copies as many, as it may.
    Attributes,
}

impl fmt::Display for LimitReached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Nodes => "the page has too many parts",
            Self::Depth => "the page has too many elements inside each other",
            Self::Attributes => "the page has too many attributes",
        })
    }
}

impl std::error::Error for LimitReached {}

/// Builds the tree that a [`Parser`](crate::Parser) reads. The parser only gives
/// orders and never asks what is in the tree, except for a node's parent, since
/// scripts can move nodes.
///
/// The parser never puts a node into itself or below itself, and `before` is
/// always a child of `parent`, unless a script has moved it. An order that has
/// become impossible is to be ignored.
pub trait TreeSink {
    /// Names a node. Equal if it is the same node.
    type Node: Copy + Eq + fmt::Debug;

    /// The document.
    fn document(&self) -> Self::Node;

    /// The node that a node is in, if it is in one.
    fn parent(&self, node: Self::Node) -> Option<Self::Node>;

    /// Makes an element, in no tree yet.
    ///
    /// # Errors
    ///
    /// [`LimitReached::Nodes`].
    fn create_element(
        &mut self,
        namespace: Namespace,
        name: String,
        attributes: Vec<Attribute>,
    ) -> Result<Self::Node, LimitReached>;

    /// The node that holds the contents of a `<template>`, apart from the tree.
    ///
    /// # Errors
    ///
    /// [`LimitReached::Nodes`].
    fn template_contents(&mut self, template: Self::Node) -> Result<Self::Node, LimitReached>;

    /// Adds a document type declaration to the end of the document.
    ///
    /// # Errors
    ///
    /// [`LimitReached::Nodes`].
    fn append_doctype(
        &mut self,
        name: String,
        public_id: String,
        system_id: String,
    ) -> Result<(), LimitReached>;

    /// Adds a comment to the end of a node.
    ///
    /// # Errors
    ///
    /// [`LimitReached::Nodes`].
    fn append_comment(&mut self, text: String, parent: Self::Node) -> Result<(), LimitReached>;

    /// Adds a processing instruction to the end of a node.
    ///
    /// # Errors
    ///
    /// [`LimitReached::Nodes`].
    fn append_instruction(
        &mut self,
        target: String,
        data: String,
        parent: Self::Node,
    ) -> Result<(), LimitReached>;

    /// Adds text before a child of a node, or to its end. If there is text just
    /// before that place, it must grow, and no node be made.
    ///
    /// # Errors
    ///
    /// [`LimitReached::Nodes`].
    fn insert_text(
        &mut self,
        text: &str,
        parent: Self::Node,
        before: Option<Self::Node>,
    ) -> Result<(), LimitReached>;

    /// Puts a node before a child of a node, or to its end, taking it from where it
    /// was.
    fn insert(&mut self, node: Self::Node, parent: Self::Node, before: Option<Self::Node>);

    /// Moves all children of a node to the end of another.
    fn move_children(&mut self, from: Self::Node, to: Self::Node);

    /// Takes a node out of the tree.
    fn detach(&mut self, node: Self::Node);

    /// Gives an element those attributes whose names it does not have yet. A page
    /// can ask for this at every tag, so it needs a limit.
    ///
    /// # Errors
    ///
    /// [`LimitReached::Attributes`].
    fn add_attributes(
        &mut self,
        element: Self::Node,
        attributes: Vec<Attribute>,
    ) -> Result<(), LimitReached>;
}
