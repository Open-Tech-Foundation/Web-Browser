use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use otf_browser_css as css;
use otf_browser_dom::{AttributeNamespace, Document, Element, Namespace, NodeData, NodeId};

/// What selectors can ask of a page that is not in the document.
#[derive(Clone, Debug, Default)]
pub struct PageState {
    /// The innermost element under the pointer.
    pub hovered: Option<NodeId>,
    /// The innermost element that is being pressed.
    pub active: Option<NodeId>,
    /// The element with the focus.
    pub focused: Option<NodeId>,
    /// Whether the user should see where the focus is, as after a key.
    pub is_focus_visible: bool,
    /// The element that the address points to.
    pub target: Option<NodeId>,
    /// The language that the server gave, for elements without any.
    pub language: String,
}

/// A document and its state, neither of which changes meanwhile.
#[derive(Debug)]
pub struct Page<'a> {
    pub(crate) document: &'a Document,
    pub(crate) state: &'a PageState,
    /// Directions that took a look at text.
    pub(crate) directions: RefCell<HashMap<NodeId, css::Direction>>,
}

impl<'a> Page<'a> {
    /// A page to ask.
    #[must_use]
    pub fn new(document: &'a Document, state: &'a PageState) -> Self {
        Self {
            document,
            state,
            directions: RefCell::default(),
        }
    }

    /// The element that a node is, if it is one.
    #[must_use]
    pub fn element(&'a self, node: NodeId) -> Option<ElementRef<'a>> {
        let element = self.document.element(node)?;
        Some(ElementRef {
            page: self,
            node,
            element,
        })
    }
}

/// An element of a page, for selectors to ask.
#[derive(Clone, Copy, Debug)]
pub struct ElementRef<'a> {
    pub(crate) page: &'a Page<'a>,
    pub(crate) node: NodeId,
    pub(crate) element: &'a Element,
}

impl<'a> ElementRef<'a> {
    /// Its node in the document.
    #[must_use]
    pub fn node(&self) -> NodeId {
        self.node
    }

    /// Itself and all it is in, from the inside out.
    pub(crate) fn ancestors(self) -> impl Iterator<Item = Self> {
        std::iter::successors(Some(self), css::Element::parent)
    }

    pub(crate) fn attribute(self, name: &str) -> Option<&'a str> {
        self.element.attribute(name)
    }

    pub(crate) fn classes(self) -> impl Iterator<Item = &'a str> {
        let classes = self.attribute("class").unwrap_or_default();
        classes
            .split([' ', '\t', '\n', '\x0C', '\r'])
            .filter(|class| !class.is_empty())
    }

    /// The nearest element from a node on, that one included.
    fn nearest(
        self,
        node: Option<NodeId>,
        step: impl Fn(&Document, NodeId) -> Option<NodeId>,
    ) -> Option<Self> {
        std::iter::successors(node, |node| step(self.page.document, *node))
            .find_map(|node| self.page.element(node))
    }
}

impl PartialEq for ElementRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.node == other.node
    }
}

impl Eq for ElementRef<'_> {}

impl Hash for ElementRef<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.node.hash(state);
    }
}

impl css::Element for ElementRef<'_> {
    fn parent(&self) -> Option<Self> {
        self.page.element(self.page.document.parent(self.node)?)
    }

    fn previous(&self) -> Option<Self> {
        self.nearest(self.page.document.previous(self.node), Document::previous)
    }

    fn next(&self) -> Option<Self> {
        self.nearest(self.page.document.next(self.node), Document::next)
    }

    fn first_child(&self) -> Option<Self> {
        self.nearest(self.page.document.first_child(self.node), Document::next)
    }

    fn name(&self) -> &str {
        &self.element.name
    }

    fn is_html(&self) -> bool {
        self.element.namespace == Namespace::Html
    }

    fn is_same_type(&self, other: &Self) -> bool {
        self.element.namespace == other.element.namespace && self.element.name == other.element.name
    }

    fn has_id(&self, id: &str) -> bool {
        self.attribute("id") == Some(id)
    }

    fn has_class(&self, class: &str) -> bool {
        self.classes().any(|one| one == class)
    }

    fn has_attribute(
        &self,
        name: &str,
        any_namespace: bool,
        test: &mut dyn FnMut(&str) -> bool,
    ) -> bool {
        self.element.attributes.iter().any(|attribute| {
            attribute.name == name
                && (any_namespace || attribute.namespace == AttributeNamespace::None)
                && test(&attribute.value)
        })
    }

    fn is_root(&self) -> bool {
        self.page.document.parent(self.node) == Some(self.page.document.root())
    }

    fn is_empty(&self) -> bool {
        let document = self.page.document;
        !document.children(self.node).any(|child| {
            matches!(
                document.data(child),
                Some(NodeData::Text(_) | NodeData::Element(_))
            )
        })
    }

    fn language(&self) -> &str {
        self.ancestors()
            .find_map(|element| {
                let is_html = css::Element::is_html(&element);
                let mut attributes = element.element.attributes.iter();
                // `xml:lang` wins, but in HTML only a script could make one.
                attributes
                    .find(|a| a.namespace == AttributeNamespace::Xml && a.name == "lang")
                    .map(|a| a.value.as_str())
                    .or_else(|| element.attribute("lang").filter(|_| is_html))
            })
            .unwrap_or(&self.page.state.language)
    }

    fn direction(&self) -> css::Direction {
        self.find_direction()
    }

    fn is(&self, state: css::State) -> bool {
        self.is_in_state(state)
    }
}
