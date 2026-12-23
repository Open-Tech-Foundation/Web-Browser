use std::fmt;
use std::num::NonZeroU32;

use crate::node::{Element, NodeData, NodeId};

/// Why a change was refused. The document is as it was before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The document has as many nodes as it may.
    Full,
    /// A node has been freed.
    Freed,
    /// A node would be inside itself, or in one that cannot hold it.
    Misplaced,
    /// The node to insert before is not a child of the parent.
    NotAChild,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Full => "the document has as many nodes as it may",
            Self::Freed => "the node has been freed",
            Self::Misplaced => "the node cannot be there",
            Self::NotAChild => "the node to insert before is not a child of the parent",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Debug)]
struct Node {
    parent: Option<NodeId>,
    previous: Option<NodeId>,
    next: Option<NodeId>,
    first: Option<NodeId>,
    last: Option<NodeId>,
    data: NodeData,
}

#[derive(Debug)]
struct Slot {
    generation: NonZeroU32,
    node: Option<Node>,
}

/// A tree of nodes, and any number of smaller trees not in it yet, or any more.
#[derive(Debug)]
pub struct Document {
    slots: Vec<Slot>,
    /// Places that can be used again.
    free: Vec<u32>,
    root: NodeId,
    limit: usize,
}

impl Document {
    /// An empty document, of at most `limit` nodes besides itself, those not in the
    /// tree included.
    #[must_use]
    pub fn new(limit: usize) -> Self {
        let root = NodeId {
            index: 0,
            generation: NonZeroU32::MIN,
        };
        let node = Node::new(NodeData::Document);
        let slots = vec![Slot {
            generation: root.generation,
            node: Some(node),
        }];
        // An index is 32 bits.
        let limit = limit.min(usize::try_from(u32::MAX).unwrap_or(usize::MAX));
        Self {
            slots,
            free: Vec::new(),
            root,
            limit,
        }
    }

    /// The document's own node.
    #[must_use]
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// How many nodes there are besides the root, in the tree or not.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.slots
            .len()
            .saturating_sub(self.free.len())
            .saturating_sub(1)
    }

    /// Makes a node that is not in the tree yet.
    ///
    /// # Errors
    ///
    /// [`Error::Full`], and [`Error::Misplaced`] for a second
    /// [`NodeData::Document`].
    pub fn create(&mut self, data: NodeData) -> Result<NodeId, Error> {
        if matches!(data, NodeData::Document) {
            return Err(Error::Misplaced);
        }
        if self.node_count() >= self.limit {
            return Err(Error::Full);
        }
        let node = Some(Node::new(data));
        if let Some(index) = self.free.pop()
            && let Some(slot) = self.slots.get_mut(to_usize(index))
        {
            slot.node = node;
            return Ok(NodeId {
                index,
                generation: slot.generation,
            });
        }
        let index = u32::try_from(self.slots.len()).map_err(|_| Error::Full)?;
        let generation = NonZeroU32::MIN;
        self.slots.push(Slot { generation, node });
        Ok(NodeId { index, generation })
    }

    /// Frees a node and all below it, template contents included, after taking it
    /// out of the tree. Their handles name nothing from now on. The root stays.
    pub fn free(&mut self, node: NodeId) {
        if node == self.root {
            return;
        }
        self.detach(node);
        let mut waiting = vec![node];
        while let Some(id) = waiting.pop() {
            let Some(slot) = self.slot_mut(id) else {
                continue;
            };
            let Some(node) = slot.node.take() else {
                continue;
            };
            // A place whose count is used up is never used again.
            if let Some(generation) = slot.generation.checked_add(1) {
                slot.generation = generation;
                self.free.push(id.index);
            }
            if let NodeData::Element(Element {
                template_contents: Some(contents),
                ..
            }) = node.data
            {
                waiting.push(contents);
            }
            let mut child = node.first;
            while let Some(id) = child {
                waiting.push(id);
                child = self.next(id);
            }
        }
    }

    /// What a node is, or `None` if it has been freed.
    #[must_use]
    pub fn data(&self, node: NodeId) -> Option<&NodeData> {
        self.node(node).map(|node| &node.data)
    }

    /// The element that a node is, if it is one.
    #[must_use]
    pub fn element(&self, node: NodeId) -> Option<&Element> {
        match self.data(node)? {
            NodeData::Element(element) => Some(element),
            _ => None,
        }
    }

    /// The element that a node is, to change it.
    pub fn element_mut(&mut self, node: NodeId) -> Option<&mut Element> {
        match &mut self.node_mut(node)?.data {
            NodeData::Element(element) => Some(element),
            _ => None,
        }
    }

    /// The node it is in.
    #[must_use]
    pub fn parent(&self, node: NodeId) -> Option<NodeId> {
        self.node(node)?.parent
    }

    /// The node before it, in the same parent.
    #[must_use]
    pub fn previous(&self, node: NodeId) -> Option<NodeId> {
        self.node(node)?.previous
    }

    /// The node after it, in the same parent.
    #[must_use]
    pub fn next(&self, node: NodeId) -> Option<NodeId> {
        self.node(node)?.next
    }

    /// Its first child.
    #[must_use]
    pub fn first_child(&self, node: NodeId) -> Option<NodeId> {
        self.node(node)?.first
    }

    /// Its last child.
    #[must_use]
    pub fn last_child(&self, node: NodeId) -> Option<NodeId> {
        self.node(node)?.last
    }

    /// Its children, in order.
    #[must_use]
    pub fn children(&self, node: NodeId) -> Children<'_> {
        Children {
            document: self,
            next: self.first_child(node),
        }
    }

    /// All below it in document order, each with its depth: 1 for a child.
    /// Template contents are not below it.
    #[must_use]
    pub fn descendants(&self, node: NodeId) -> Descendants<'_> {
        Descendants {
            document: self,
            next: self.first_child(node).map(|child| (child, 1)),
        }
    }

    /// Puts a node at the end of a parent, taking it from where it was.
    ///
    /// # Errors
    ///
    /// See [`insert`](Self::insert).
    pub fn append(&mut self, node: NodeId, parent: NodeId) -> Result<(), Error> {
        self.insert(node, parent, None)
    }

    /// Puts a node into a parent, before one of its children or at the end, taking
    /// it from where it was. A fragment stays where it is, and its children go.
    ///
    /// # Errors
    ///
    /// [`Error::Freed`], [`Error::NotAChild`] and [`Error::Misplaced`].
    pub fn insert(
        &mut self,
        node: NodeId,
        parent: NodeId,
        before: Option<NodeId>,
    ) -> Result<(), Error> {
        let data = self.data(node).ok_or(Error::Freed)?;
        let holder = self.data(parent).ok_or(Error::Freed)?;
        let fits = match data {
            NodeData::Document => false,
            NodeData::Fragment => {
                return self.move_children(node, parent, before);
            }
            NodeData::Doctype { .. } => matches!(holder, NodeData::Document),
            NodeData::Text(_) => matches!(holder, NodeData::Fragment | NodeData::Element(_)),
            _ => matches!(
                holder,
                NodeData::Document | NodeData::Fragment | NodeData::Element(_)
            ),
        };
        if let Some(before) = before
            && self.node(before).ok_or(Error::Freed)?.parent != Some(parent)
        {
            return Err(Error::NotAChild);
        }
        if !fits || self.is_inside(parent, node) {
            return Err(Error::Misplaced);
        }
        // Before itself is where it is.
        let before = if before == Some(node) {
            self.next(node)
        } else {
            before
        };
        self.detach(node);
        self.link(node, parent, before);
        Ok(())
    }

    /// Puts text into a parent, before one of its children or at the end. If there
    /// is text just before that place, it grows; no node is made.
    ///
    /// # Errors
    ///
    /// As [`insert`](Self::insert), and [`Error::Full`].
    pub fn insert_text(
        &mut self,
        text: &str,
        parent: NodeId,
        before: Option<NodeId>,
    ) -> Result<(), Error> {
        let previous = match before {
            Some(before) => {
                let node = self.node(before).ok_or(Error::Freed)?;
                if node.parent != Some(parent) {
                    return Err(Error::NotAChild);
                }
                node.previous
            }
            None => self.last_child(parent),
        };
        if let Some(previous) = previous
            && let Some(Node {
                data: NodeData::Text(data),
                ..
            }) = self.node_mut(previous)
        {
            data.push_str(text);
            return Ok(());
        }
        let node = self.create(NodeData::Text(text.to_owned()))?;
        self.insert(node, parent, before)
            .inspect_err(|_| self.free(node))
    }

    /// Moves all children of a node into another, before one of its children or at
    /// the end.
    ///
    /// # Errors
    ///
    /// As [`insert`](Self::insert). Those before the one refused have moved.
    pub fn move_children(
        &mut self,
        from: NodeId,
        to: NodeId,
        before: Option<NodeId>,
    ) -> Result<(), Error> {
        if from == to {
            return Err(Error::Misplaced);
        }
        while let Some(child) = self.first_child(from) {
            self.insert(child, to, before)?;
        }
        Ok(())
    }

    /// Takes a node, with all below it, out of its parent.
    pub fn detach(&mut self, node: NodeId) {
        let Some(this) = self.node_mut(node) else {
            return;
        };
        let (previous, next) = (this.previous.take(), this.next.take());
        let Some(parent) = this.parent.take() else {
            return;
        };
        match previous.and_then(|id| self.node_mut(id)) {
            Some(previous) => previous.next = next,
            None => self.update(parent, |parent| parent.first = next),
        }
        match next.and_then(|id| self.node_mut(id)) {
            Some(next) => next.previous = previous,
            None => self.update(parent, |parent| parent.last = previous),
        }
    }

    /// Connects a node that has no parent. All handles must be good.
    fn link(&mut self, node: NodeId, parent: NodeId, before: Option<NodeId>) {
        let previous = match before {
            Some(before) => self.previous(before),
            None => self.last_child(parent),
        };
        self.update(node, |node| {
            node.parent = Some(parent);
            node.previous = previous;
            node.next = before;
        });
        match previous {
            Some(previous) => self.update(previous, |previous| previous.next = Some(node)),
            None => self.update(parent, |parent| parent.first = Some(node)),
        }
        match before {
            Some(next) => self.update(next, |next| next.previous = Some(node)),
            None => self.update(parent, |parent| parent.last = Some(node)),
        }
    }

    /// Whether `inner` is `outer` or below it. Not asked of a node that has nothing
    /// below it, such as each one that a parser adds.
    fn is_inside(&self, inner: NodeId, outer: NodeId) -> bool {
        if inner == outer {
            return true;
        }
        if self.first_child(outer).is_none() {
            return false;
        }
        std::iter::successors(Some(inner), |&id| self.parent(id)).any(|id| id == outer)
    }

    fn update(&mut self, node: NodeId, change: impl FnOnce(&mut Node)) {
        if let Some(node) = self.node_mut(node) {
            change(node);
        }
    }

    fn node(&self, id: NodeId) -> Option<&Node> {
        let slot = self.slots.get(to_usize(id.index))?;
        slot.node
            .as_ref()
            .filter(|_| slot.generation == id.generation)
    }

    fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.slot_mut(id)?.node.as_mut()
    }

    fn slot_mut(&mut self, id: NodeId) -> Option<&mut Slot> {
        let slot = self.slots.get_mut(to_usize(id.index))?;
        (slot.generation == id.generation).then_some(slot)
    }
}

impl Node {
    fn new(data: NodeData) -> Self {
        Self {
            parent: None,
            previous: None,
            next: None,
            first: None,
            last: None,
            data,
        }
    }
}

/// An index that is too large for the machine is one that is not there.
fn to_usize(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

/// The children of a node. See [`Document::children`].
#[derive(Clone, Debug)]
pub struct Children<'a> {
    document: &'a Document,
    next: Option<NodeId>,
}

impl Iterator for Children<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let node = self.next?;
        self.next = self.document.next(node);
        Some(node)
    }
}

/// All nodes below one. See [`Document::descendants`].
#[derive(Clone, Debug)]
pub struct Descendants<'a> {
    document: &'a Document,
    next: Option<(NodeId, usize)>,
}

impl Iterator for Descendants<'_> {
    type Item = (NodeId, usize);

    fn next(&mut self) -> Option<Self::Item> {
        let (node, depth) = self.next?;
        self.next = if let Some(child) = self.document.first_child(node) {
            Some((child, depth.saturating_add(1)))
        } else {
            // Up, until there is a next one, but not out of where it began.
            let (mut up, mut level) = (node, depth);
            loop {
                if let Some(next) = self.document.next(up) {
                    break Some((next, level));
                }
                level = level.saturating_sub(1);
                match self.document.parent(up) {
                    Some(parent) if level > 0 => up = parent,
                    _ => break None,
                }
            }
        };
        Some((node, depth))
    }
}
