use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use otf_browser_dom::{NodeData, NodeId};
use otf_browser_style::values::{
    AutoLength, Display, Inside, LengthPercentage, Outside, Position, TextDirection, TextIndent,
};
use otf_browser_style::{BoxStyle, Computed, Impact};

use crate::boxes::{BoxTree, Content, Item, LayoutBox, Lines};
use crate::text::OBJECT;
use crate::{BoxId, LimitReached, Source, Special, white_space};

/// How many boxes a page may have.
const MAX_BOXES: usize = 2_000_000;

/// Something that is no longer as it was when the boxes were made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// An element has another style. If others get theirs from it, each of them is a
    /// change too.
    Style(NodeId),
    /// Nodes in this one were added, removed or moved, or its text is another, or it has
    /// become something [`Special`].
    Contents(NodeId),
}

/// The part of the style of anonymous blocks that is not inherited.
static BLOCK: LazyLock<Arc<BoxStyle>> = LazyLock::new(|| {
    Arc::new(BoxStyle {
        display: Display::BLOCK,
        ..BoxStyle::default()
    })
});

fn anonymous(style: &Computed) -> Computed {
    let mut style = style.anonymous();
    style.boxes = Arc::clone(&BLOCK);
    style
}

/// The same for one with lines. CSS 2 §16.1: they are only indented if they are the first
/// thing in the box around them. Items stand for themselves.
fn anonymous_lines(style: &Computed, is_first: bool) -> Computed {
    let mut own = anonymous(style);
    if !is_first && !style.boxes.display.has_items() {
        Arc::make_mut(&mut own.text).indent = TextIndent {
            length: LengthPercentage::ZERO,
            hanging: false,
            each_line: false,
        };
    }
    own
}

/// A box whose contents are being collected.
struct Open {
    id: BoxId,
    blocks: Vec<BoxId>,
    /// How many of them were looked at, and whether one of those follows the others and
    /// does not float.
    looked_at: usize,
    has_block: bool,
    lines: Lines,
    after_space: bool,
    /// Whose style text has here, the innermost last: inline boxes, and elements without
    /// a box, for which it is false.
    owners: Vec<(BoxId, bool)>,
    inlines: Vec<BoxId>,
}

impl Open {
    fn new(id: BoxId) -> Self {
        Self {
            id,
            blocks: Vec::new(),
            looked_at: 0,
            has_block: false,
            lines: Lines::default(),
            after_space: true,
            owners: Vec::new(),
            inlines: Vec::new(),
        }
    }
}

/// What a node was, for when all in it is done.
enum Entered {
    /// It has a box of its own with blocks or lines.
    Container,
    /// It has an inline box.
    Inline(BoxId),
    /// It has no box.
    Contents,
}

struct Builder<'a, 's> {
    source: &'a Source<'s>,
    tree: &'a mut BoxTree,
    /// These need new boxes.
    changed: &'a HashSet<NodeId>,
    now: u64,
    open: Vec<Open>,
    outdated: &'a mut Outdated,
}

impl BoxTree {
    /// Makes the boxes of a page.
    pub(crate) fn new(source: &Source<'_>) -> Result<Self, LimitReached> {
        let window = LayoutBox {
            style: anonymous(&Computed::default()),
            node: None,
            parent: None,
            content: Content::Blocks(Vec::new()),
            inlines: Vec::new(),
            is_page: true,
            inside: None,
            scrolls_window: false,
            is_item: false,
            built: 0,
        };
        let mut tree = Self {
            boxes: vec![Some(window)],
            free: Vec::new(),
            by_node: std::collections::HashMap::new(),
            scrolls_window: source.scrolls_window,
            root: BoxId(0),
        };
        tree.build(source, None, &HashSet::new(), 1, &mut Outdated::default())?;
        Ok(tree)
    }

    /// Makes what is in a box again, `None` being the window. What is in it and is no
    /// part of its lines is used again, unless it `changed`.
    fn build(
        &mut self,
        source: &Source<'_>,
        node: Option<NodeId>,
        changed: &HashSet<NodeId>,
        now: u64,
        outdated: &mut Outdated,
    ) -> Result<(), LimitReached> {
        let id = node.map_or(Some(self.root), |node| self.of(node));
        let Some(found) = id.and_then(|id| Some((id, self.get_mut(id)?))) else {
            return Ok(());
        };
        let (id, container) = found;
        let old = std::mem::replace(&mut container.content, Content::Blocks(Vec::new()));
        let inlines = std::mem::take(&mut container.inlines);
        let mut builder = Builder {
            source,
            tree: self,
            changed,
            now,
            open: vec![Open::new(id)],
            outdated,
        };
        builder.walk(node.unwrap_or(source.document.root()))?;
        builder.finish()?;
        self.free_unused(id, &old, inlines, now);
        Ok(())
    }

    /// Frees what was in a box and is in none now. It may have moved to another one.
    fn free_unused(&mut self, holder: BoxId, content: &Content, inlines: Vec<BoxId>, now: u64) {
        // Inline boxes are never used again. The others know which box holds them.
        let mut rest: Vec<(Option<BoxId>, BoxId)> = Vec::new();
        let add = |rest: &mut Vec<_>, holder, content: &Content, inlines: Vec<BoxId>| {
            rest.extend(inlines.into_iter().map(|id| (None, id)));
            rest.extend(content.boxes().into_iter().map(|id| (Some(holder), id)));
        };
        add(&mut rest, holder, content, inlines);
        while let Some((holder, id)) = rest.pop() {
            let place = usize::try_from(id.0).ok();
            let Some(place) = place.and_then(|at| self.boxes.get_mut(at)) else {
                continue;
            };
            let is_unused = |old: &mut LayoutBox| {
                old.built != now && (holder.is_none() || old.parent == holder)
            };
            let Some(old) = place.take_if(is_unused) else {
                continue;
            };
            self.free.push(id);
            if let Some(node) = old.node
                && self.by_node.get(&node) == Some(&id)
            {
                self.by_node.remove(&node);
            }
            add(&mut rest, id, &old.content, old.inlines);
        }
    }

    /// Follows changes of the document or its styles. Gives the boxes that have to be
    /// laid out again: those whose answers no longer count, `made` being new ones.
    pub(crate) fn change(
        &mut self,
        source: &Source<'_>,
        changes: &[Change],
        now: &mut u64,
    ) -> Result<Outdated, LimitReached> {
        let document = source.document;
        let mut outdated = Outdated::default();
        let mut changed = HashSet::new();
        let mut containers = Vec::new();
        if self.scrolls_window != source.scrolls_window {
            let old = std::mem::replace(&mut self.scrolls_window, source.scrolls_window);
            for (node, is_it) in [(old, false), (source.scrolls_window, true)] {
                if let Some(id) = node.and_then(|node| self.of(node))
                    && let Some(found) = self.get_mut(id)
                {
                    found.scrolls_window = is_it;
                    outdated.boxes.push(id);
                }
            }
        }
        for change in changes {
            match *change {
                Change::Style(node) => {
                    if self.restyle(source, node, &mut outdated.boxes) == Impact::Boxes {
                        changed.insert(node);
                        let parent = document.parent(node).unwrap_or(document.root());
                        containers.extend(self.container(source, parent));
                    }
                }
                Change::Contents(node) => {
                    let is_replaced = self.of(node).and_then(|id| self.get(id));
                    let is_replaced =
                        is_replaced.is_some_and(|b| matches!(b.content, Content::Replaced(_)));
                    if is_replaced || (source.special)(node).is_some() {
                        changed.insert(node);
                        let parent = document.parent(node).unwrap_or(document.root());
                        containers.extend(self.container(source, parent));
                    } else {
                        containers.extend(self.container(source, node));
                    }
                }
            }
        }

        // From the outside in: what is made on the way needs not be made twice.
        let mut found = HashSet::new();
        let mut containers: Vec<(usize, Option<NodeId>)> = containers
            .into_iter()
            .filter(|node| found.insert(*node))
            .map(|node| {
                let path = std::iter::successors(node, |node| document.parent(*node));
                (path.count(), node)
            })
            .collect();
        containers.sort_by_key(|(depth, _)| *depth);
        for (_, node) in containers {
            let id = node.map_or(Some(self.root), |node| self.of(node));
            let is_container = |id| {
                let found = self.get(id);
                found.is_some_and(|b| matches!(b.content, Content::Blocks(_) | Content::Lines(_)))
            };
            let Some(id) = id.filter(|id| is_container(*id)) else {
                continue;
            };
            if !outdated.made.contains(&id) {
                *now = now.saturating_add(1);
                self.build(source, node, &changed, *now, &mut outdated)?;
                outdated.boxes.push(id);
            }
        }
        Ok(outdated)
    }

    /// Gives a box its new style, if it can stay. It is `outdated` if it can, but has to
    /// be laid out again.
    fn restyle(&mut self, source: &Source<'_>, node: NodeId, outdated: &mut Vec<BoxId>) -> Impact {
        let (Some(id), Some(new)) = (self.of(node), (source.style)(node)) else {
            return Impact::Boxes;
        };
        let Some(old) = self.get_mut(id) else {
            return Impact::Boxes;
        };
        let impact = old.style.impact(&new.computed);
        // Whether there are lines at all can depend on the edges of an inline box, and one
        // that a block has cut is in several.
        let is_inline = matches!(old.content, Content::Inline);
        if impact == Impact::Boxes || (is_inline && impact == Impact::Layout) {
            return Impact::Boxes;
        }
        old.style = new.computed.clone();
        if let Content::Blocks(blocks) = &old.content {
            // The blocks that it needed for its lines get theirs from it.
            let mut is_first = true;
            for id in blocks.clone() {
                let Some(block) = self.get_mut(id) else {
                    continue;
                };
                if block.node.is_none() {
                    block.style = anonymous_lines(&new.computed, is_first);
                    if impact == Impact::Layout {
                        outdated.push(id);
                    }
                }
                is_first &= block.is_apart();
            }
        }
        if impact == Impact::Layout {
            outdated.push(id);
        }
        impact
    }

    /// The node whose box holds what is in this one: its own, or one around it.
    /// `Some(None)` is the window. There is none if what is in it has no boxes.
    fn container(&self, source: &Source<'_>, node: NodeId) -> Option<Option<NodeId>> {
        let document = source.document;
        for node in std::iter::successors(Some(node), |node| document.parent(*node)) {
            if document.element(node).is_none() {
                continue;
            }
            if let Some(found) = self.of(node).and_then(|id| self.get(id)) {
                match found.content {
                    Content::Blocks(_) | Content::Lines(_) => return Some(Some(node)),
                    Content::Inline => {}
                    Content::Replaced(_) => return None,
                }
            } else {
                // If this just changed, it is a change of its own.
                let style = (source.style)(node)?;
                if style.computed.boxes.display == Display::None {
                    return None;
                }
            }
        }
        Some(None)
    }
}

/// The boxes whose answers no longer count.
#[derive(Default)]
pub(crate) struct Outdated {
    /// These, and all around them.
    pub boxes: Vec<BoxId>,
    /// New ones. They may have the names of others that are gone.
    pub made: HashSet<BoxId>,
}

impl Content {
    /// The boxes in it, except inline ones.
    fn boxes(&self) -> Vec<BoxId> {
        match self {
            Self::Blocks(blocks) => blocks.clone(),
            Self::Lines(lines) => lines.boxes().collect(),
            Self::Replaced(_) | Self::Inline => Vec::new(),
        }
    }
}

impl Lines {
    fn boxes(&self) -> impl Iterator<Item = BoxId> + '_ {
        self.items.iter().filter_map(|item| match item {
            Item::Atom { id, .. } | Item::Apart(id) => Some(*id),
            _ => None,
        })
    }
}

impl Builder<'_, '_> {
    fn walk(&mut self, top: NodeId) -> Result<(), LimitReached> {
        let document = self.source.document;
        let mut path: Vec<(NodeId, Entered)> = Vec::new();
        let mut next = document.first_child(top);
        loop {
            if let Some(node) = next {
                next = if let Some(entered) = self.enter(node)? {
                    path.push((node, entered));
                    document.first_child(node)
                } else {
                    document.next(node)
                };
            } else if let Some((node, entered)) = path.pop() {
                match entered {
                    Entered::Container => self.finish()?,
                    Entered::Inline(id) => self.close_inline(id),
                    Entered::Contents => {
                        if let Some(open) = self.open.last_mut() {
                            open.owners.pop();
                        }
                    }
                }
                next = document.next(node);
            } else {
                return Ok(());
            }
        }
    }

    /// Whether what is in the node is to be walked through.
    fn enter(&mut self, node: NodeId) -> Result<Option<Entered>, LimitReached> {
        match self.source.document.data(node) {
            Some(NodeData::Text(text)) => {
                self.add_text(text);
                return Ok(None);
            }
            Some(NodeData::Element(_)) => {}
            _ => return Ok(None),
        }
        let Some(style) = (self.source.style)(node) else {
            return Ok(None);
        };
        let style = &style.computed;
        let special = (self.source.special)(node);
        let is_inline = match style.boxes.display {
            Display::None => return Ok(None),
            Display::Contents if special.is_some() => return Ok(None),
            Display::Contents => {
                let content = Content::Inline;
                let id = self.create(style.clone(), None, content)?;
                if let Some(open) = self.open.last_mut() {
                    open.owners.push((id, false));
                    open.inlines.push(id);
                }
                return Ok(Some(Entered::Contents));
            }
            Display::Box {
                outside, inside, ..
            } => outside == Outside::Inline && inside == Inside::Flow,
            Display::Table(_) => false,
        };
        match special {
            Some(Special::LineBreak) => {
                if let Some(open) = self.open.last_mut() {
                    let id = open.owners.last().map_or(open.id, |(id, _)| *id);
                    let range = open.lines.mark('\n');
                    open.lines.items.push(Item::Break { id, range });
                    open.after_space = true;
                }
                Ok(None)
            }
            Some(Special::Replaced(natural)) => {
                let id = match self.reuse(node) {
                    Some(id) => id,
                    None => self.create(style.clone(), Some(node), Content::Replaced(natural))?,
                };
                self.place(id, style)?;
                Ok(None)
            }
            None if is_inline => {
                let content = Content::Inline;
                let id = self.create(style.clone(), Some(node), content)?;
                if let Some(open) = self.open.last_mut() {
                    open.lines.items.push(Item::Open { id, is_first: true });
                    open.owners.push((id, true));
                    open.inlines.push(id);
                }
                Ok(Some(Entered::Inline(id)))
            }
            None => {
                if let Some(id) = self.reuse(node) {
                    self.place(id, style)?;
                    return Ok(None);
                }
                let id = self.create(style.clone(), Some(node), Content::Blocks(Vec::new()))?;
                self.place(id, style)?;
                self.open.push(Open::new(id));
                Ok(Some(Entered::Container))
            }
        }
    }

    /// The box that an element has already, if it can stay as it is.
    fn reuse(&mut self, node: NodeId) -> Option<BoxId> {
        if self.changed.contains(&node) {
            return None;
        }
        let id = self.tree.of(node)?;
        let parent = self.open.last().map(|open| open.id);
        let found = self.tree.get_mut(id)?;
        if matches!(found.content, Content::Inline) {
            return None;
        }
        found.built = self.now;
        found.parent = parent;
        let (inside, is_item) = (self.inside(), self.has_items());
        let found = self.tree.get_mut(id)?;
        found.inside = inside;
        if found.is_item != is_item {
            found.is_item = is_item;
            // Its answers were for another kind of box.
            self.outdated.boxes.push(id);
        }
        Some(id)
    }

    /// Whether what is in the innermost open box are items.
    fn has_items(&self) -> bool {
        (self.open.last()).is_some_and(|open| self.has_items_in(open.id))
    }

    fn has_items_in(&self, id: BoxId) -> bool {
        let found = self.tree.get(id);
        found.is_some_and(|found| found.style.boxes.display.has_items())
    }

    /// The innermost inline box with a `position` that is open.
    fn inside(&self) -> Option<BoxId> {
        let owners = self.open.last()?.owners.iter().rev();
        let mut inline = owners.filter(|(_, is_box)| *is_box).map(|(id, _)| *id);
        inline.find(|id| {
            let found = self.tree.get(*id);
            found.is_some_and(|b| b.style.boxes.position != Position::Static)
        })
    }

    fn create(
        &mut self,
        style: Computed,
        node: Option<NodeId>,
        content: Content,
    ) -> Result<BoxId, LimitReached> {
        let document = self.source.document;
        let new = LayoutBox {
            style,
            node,
            parent: self.open.last().map(|open| open.id),
            content,
            inlines: Vec::new(),
            is_page: node.is_some_and(|node| document.parent(node) == Some(document.root())),
            // A block that is only there for lines can have them from around it, too.
            inside: node.and_then(|_| self.inside()),
            scrolls_window: node.is_some() && node == self.source.scrolls_window,
            is_item: self.has_items(),
            built: self.now,
        };
        let id = if let Some(id) = self.tree.free.pop() {
            if let Some(place) = usize::try_from(id.0)
                .ok()
                .and_then(|at| self.tree.boxes.get_mut(at))
            {
                *place = Some(new);
            }
            id
        } else {
            if self.tree.boxes.len() >= MAX_BOXES {
                return Err(LimitReached::Boxes);
            }
            let id = u32::try_from(self.tree.boxes.len()).map_err(|_| LimitReached::Boxes)?;
            self.tree.boxes.push(Some(new));
            BoxId(id)
        };
        if let Some(node) = node {
            self.tree.by_node.insert(node, id);
        }
        self.outdated.made.insert(id);
        Ok(id)
    }

    /// Puts a box that is not inline where it belongs.
    fn place(&mut self, id: BoxId, style: &Computed) -> Result<(), LimitReached> {
        let is_block = matches!(
            style.boxes.display,
            Display::Box {
                outside: Outside::Block,
                ..
            } | Display::Table(_)
        );
        if self.has_items() {
            // Text before and after it is not in the same item.
            self.end_lines()?;
            if let Some(open) = self.open.last_mut() {
                open.blocks.push(id);
            }
        } else if self.tree.get(id).is_some_and(LayoutBox::is_apart) {
            if let Some(open) = self.open.last_mut() {
                open.lines.items.push(Item::Apart(id));
            }
        } else if is_block {
            self.end_lines()?;
            if let Some(open) = self.open.last_mut() {
                open.blocks.push(id);
            }
        } else if let Some(open) = self.open.last_mut() {
            let range = open.lines.mark(OBJECT);
            open.lines.items.push(Item::Atom { id, range });
            open.after_space = false;
        }
        Ok(())
    }

    fn add_text(&mut self, text: &str) {
        let Some(open) = self.open.last_mut() else {
            return;
        };
        let id = open.owners.last().map_or(open.id, |(id, _)| *id);
        let Some(owner) = self.tree.get(id) else {
            return;
        };
        let mode = owner.style.text.white_space;
        let start = open.lines.text.len();
        white_space::add(&mut open.lines.text, text, mode, &mut open.after_space);
        let range = start..open.lines.text.len();
        if !range.is_empty() {
            open.lines.items.push(Item::Text { id, range });
        }
    }

    fn close_inline(&mut self, id: BoxId) {
        if let Some(open) = self.open.last_mut() {
            open.owners.pop();
            open.lines.items.push(Item::Close { id, is_last: true });
        }
    }

    /// Ends the lines so far, because a block comes, or because the box ends. If there
    /// are any, they get a block of their own.
    fn end_lines(&mut self) -> Result<(), LimitReached> {
        let Some(mut open) = self.open.pop() else {
            return Ok(());
        };
        let mut lines = std::mem::take(&mut open.lines);
        let has_lines = self.has_lines(&lines) && !(self.has_items_in(open.id) && is_blank(&lines));
        let cut = open.owners.iter().filter(|(_, is_box)| *is_box);
        let cut: Vec<BoxId> = cut.map(|(id, _)| *id).collect();
        for &id in &cut {
            let item = Item::Open {
                id,
                is_first: false,
            };
            open.lines.items.push(item);
        }
        open.after_space = true;
        if has_lines {
            for &id in cut.iter().rev() {
                lines.items.push(Item::Close { id, is_last: false });
            }
            let new = open.blocks.get(open.looked_at..).unwrap_or_default();
            let mut new = new.iter().filter_map(|id| self.tree.get(*id));
            open.has_block |= new.any(|block| !block.is_apart());
            open.looked_at = open.blocks.len();
            let style = self.tree.get(open.id);
            let style = style.map(|b| anonymous_lines(&b.style, !open.has_block));
            let parent = open.id;
            self.open.push(open);
            let id = self.create(style.unwrap_or_default(), None, Content::Blocks(Vec::new()))?;
            for item in &lines.items {
                if let Some(inner) = self.tree.get_mut(item.id()).filter(|_| item.id() != parent) {
                    inner.parent = Some(id);
                }
            }
            if let Some(block) = self.tree.get_mut(id) {
                block.content = Content::Lines(lines);
            }
            if let Some(open) = self.open.last_mut() {
                open.blocks.push(id);
            }
        } else {
            open.blocks.extend(lines.boxes());
            self.open.push(open);
        }
        Ok(())
    }

    /// Whether an inline box has a margin, border or padding on one side.
    fn has_edge(&self, id: BoxId, is_start: bool) -> bool {
        let Some(inline) = self.tree.get(id) else {
            return false;
        };
        let Computed {
            boxes,
            border,
            direction,
            ..
        } = &inline.style;
        let is_left = is_start == (direction.direction == TextDirection::Ltr);
        let (margin, border, padding) = if is_left {
            (&boxes.margin_left, border.left_width, &boxes.padding_left)
        } else {
            (
                &boxes.margin_right,
                border.right_width,
                &boxes.padding_right,
            )
        };
        *margin != AutoLength::ZERO || border.0 != 0.0 || *padding != LengthPercentage::ZERO
    }

    /// CSS 2 §9.4.2: whether there is anything in it that makes a line.
    fn has_lines(&self, lines: &Lines) -> bool {
        lines.items.iter().any(|item| match item {
            Item::Text { .. } | Item::Atom { .. } | Item::Break { .. } => true,
            Item::Open { id, is_first } => *is_first && self.has_edge(*id, true),
            Item::Close { id, is_last } => *is_last && self.has_edge(*id, false),
            Item::Apart(_) => false,
        })
    }

    /// The box is complete.
    fn finish(&mut self) -> Result<(), LimitReached> {
        let has_blocks = self
            .open
            .last()
            .is_some_and(|open| !open.blocks.is_empty() || !self.has_lines(&open.lines));
        let has_blocks = has_blocks || self.has_items();
        if has_blocks {
            self.end_lines()?;
        }
        let Some(open) = self.open.pop() else {
            return Ok(());
        };
        if let Some(done) = self.tree.get_mut(open.id) {
            done.content = if has_blocks {
                Content::Blocks(open.blocks)
            } else {
                Content::Lines(open.lines)
            };
            done.inlines = open.inlines;
        }
        Ok(())
    }
}

/// Whether there is only white space, which makes no item.
fn is_blank(lines: &Lines) -> bool {
    let is_text = |item: &Item| matches!(item, Item::Text { .. });
    lines.items.iter().all(is_text) && lines.text.chars().all(|c| c.is_ascii_whitespace())
}
