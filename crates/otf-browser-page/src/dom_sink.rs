use otf_browser_dom::{Document, Element, Error, NodeData, NodeId};
use otf_browser_html::{self as html, LimitReached, TreeSink};

/// How many attributes an element may have for more to be added by another tag,
/// each of which looks through all of them. One tag can have any number.
const MAX_ADDED_TO: usize = 1000;

/// Lets the HTML parser build a [`Document`].
#[derive(Debug)]
pub struct DomSink {
    document: Document,
}

impl DomSink {
    /// Builds into this document.
    #[must_use]
    pub fn new(document: Document) -> Self {
        Self { document }
    }

    /// The document so far.
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The document.
    #[must_use]
    pub fn into_document(self) -> Document {
        self.document
    }

    fn append(&mut self, data: NodeData, parent: NodeId) -> Result<(), LimitReached> {
        let node = self
            .document
            .create(data)
            .map_err(|_| LimitReached::Nodes)?;
        if self.document.append(node, parent).is_err() {
            self.document.free(node);
        }
        Ok(())
    }
}

impl TreeSink for DomSink {
    type Node = NodeId;

    fn document(&self) -> NodeId {
        self.document.root()
    }

    fn parent(&self, node: NodeId) -> Option<NodeId> {
        self.document.parent(node)
    }

    fn create_element(
        &mut self,
        namespace: html::Namespace,
        name: String,
        attributes: Vec<html::Attribute>,
    ) -> Result<NodeId, LimitReached> {
        let namespace = match namespace {
            html::Namespace::Html => otf_browser_dom::Namespace::Html,
            html::Namespace::Svg => otf_browser_dom::Namespace::Svg,
            html::Namespace::MathMl => otf_browser_dom::Namespace::MathMl,
        };
        let attributes = attributes.into_iter().map(attribute).collect();
        let element = Element {
            namespace,
            name,
            attributes,
            template_contents: None,
        };
        self.document
            .create(NodeData::Element(element))
            .map_err(|_| LimitReached::Nodes)
    }

    fn template_contents(&mut self, template: NodeId) -> Result<NodeId, LimitReached> {
        let contents = self
            .document
            .element(template)
            .and_then(|e| e.template_contents);
        if let Some(contents) = contents {
            return Ok(contents);
        }
        let contents = self
            .document
            .create(NodeData::Fragment)
            .map_err(|_| LimitReached::Nodes)?;
        if let Some(element) = self.document.element_mut(template) {
            element.template_contents = Some(contents);
        }
        Ok(contents)
    }

    fn append_doctype(
        &mut self,
        name: String,
        public_id: String,
        system_id: String,
    ) -> Result<(), LimitReached> {
        let root = self.document.root();
        self.append(
            NodeData::Doctype {
                name,
                public_id,
                system_id,
            },
            root,
        )
    }

    fn append_comment(&mut self, text: String, parent: NodeId) -> Result<(), LimitReached> {
        self.append(NodeData::Comment(text), parent)
    }

    fn append_instruction(
        &mut self,
        target: String,
        data: String,
        parent: NodeId,
    ) -> Result<(), LimitReached> {
        self.append(NodeData::ProcessingInstruction { target, data }, parent)
    }

    fn insert_text(
        &mut self,
        text: &str,
        parent: NodeId,
        before: Option<NodeId>,
    ) -> Result<(), LimitReached> {
        match self.document.insert_text(text, parent, before) {
            Err(Error::Full) => Err(LimitReached::Nodes),
            _ => Ok(()),
        }
    }

    // What has become impossible is ignored, as the standard asks. Only a script
    // could have made it so.

    fn insert(&mut self, node: NodeId, parent: NodeId, before: Option<NodeId>) {
        let _ = self.document.insert(node, parent, before);
    }

    fn move_children(&mut self, from: NodeId, to: NodeId) {
        let _ = self.document.move_children(from, to, None);
    }

    fn detach(&mut self, node: NodeId) {
        self.document.detach(node);
    }

    fn add_attributes(
        &mut self,
        element: NodeId,
        attributes: Vec<html::Attribute>,
    ) -> Result<(), LimitReached> {
        let Some(element) = self.document.element_mut(element) else {
            return Ok(());
        };
        if !attributes.is_empty()
            && element.attributes.len().saturating_add(attributes.len()) > MAX_ADDED_TO
        {
            return Err(LimitReached::Attributes);
        }
        for new in attributes.into_iter().map(attribute) {
            let known =
                |a: &otf_browser_dom::Attribute| a.name == new.name && a.namespace == new.namespace;
            if !element.attributes.iter().any(known) {
                element.attributes.push(new);
            }
        }
        Ok(())
    }
}

fn attribute(attribute: html::Attribute) -> otf_browser_dom::Attribute {
    let namespace = match attribute.namespace {
        html::AttributeNamespace::None => otf_browser_dom::AttributeNamespace::None,
        html::AttributeNamespace::XLink => otf_browser_dom::AttributeNamespace::XLink,
        html::AttributeNamespace::Xml => otf_browser_dom::AttributeNamespace::Xml,
        html::AttributeNamespace::Xmlns => otf_browser_dom::AttributeNamespace::Xmlns,
    };
    otf_browser_dom::Attribute {
        namespace,
        name: attribute.name,
        value: attribute.value,
    }
}
