use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use otf_browser_dom::{NodeData, NodeId};
use otf_browser_style::values::{
    AutoLength, Display, Inside, LengthPercentage, Outside, Position, TablePart, TextDirection,
    TextIndent, UnicodeBidi,
};
use otf_browser_style::{BoxStyle, Computed, Impact};

use crate::bidi::Bidi;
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
    if style.boxes.unicode_bidi != UnicodeBidi::Normal {
        // The text in it is still that of the box around it.
        Arc::make_mut(&mut own.boxes).unicode_bidi = style.boxes.unicode_bidi;
    }
    if !is_first && !style.boxes.display.has_items() {
        Arc::make_mut(&mut own.text).indent = TextIndent {
            length: LengthPercentage::ZERO,
            hanging: false,
            each_line: false,
        };
    }
    own
}

/// What a box is for the structure of tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Table,
    Caption,
    ColumnGroup,
    Column,
    RowGroup,
    Row,
    Cell,
    /// Nothing of that, as a child. As a parent, one that holds text and blocks, such as a
    /// cell.
    Flow,
}

impl Kind {
    /// What it is in the box around it.
    fn of(display: Display) -> Self {
        match display {
            Display::Table(part) => match part {
                TablePart::RowGroup | TablePart::HeaderGroup | TablePart::FooterGroup => {
                    Self::RowGroup
                }
                TablePart::Row => Self::Row,
                TablePart::ColumnGroup => Self::ColumnGroup,
                TablePart::Column => Self::Column,
                TablePart::Cell => Self::Cell,
                TablePart::Caption => Self::Caption,
            },
            _ => Self::Flow,
        }
    }

    /// What it is for what is in it.
    fn around(display: Display) -> Self {
        match display {
            Display::Box {
                inside: Inside::Table,
                ..
            } => Self::Table,
            _ => match Self::of(display) {
                Self::Cell | Self::Caption => Self::Flow,
                kind => kind,
            },
        }
    }

    /// Whether what is in it is a part of the table, and no text.
    fn is_structure(self) -> bool {
        self != Self::Flow
    }

    /// Whether it can be right around the other.
    fn takes(self, child: Self) -> bool {
        match self {
            Self::Table => !matches!(child, Self::Table | Self::Cell | Self::Flow),
            Self::RowGroup => child == Self::Row,
            Self::Row => child == Self::Cell,
            Self::ColumnGroup => child == Self::Column,
            Self::Flow => child == Self::Flow,
            Self::Column | Self::Cell | Self::Caption => false,
        }
    }
}

/// A box whose contents are being collected.
struct Open {
    id: BoxId,
    /// What it is for what is in it.
    kind: Kind,
    /// Whether it was only needed to make a table complete. It ends as soon as something
    /// comes that is not for it.
    is_missing: bool,
    /// White space after what is in it, which counts only if no more parts of the table
    /// follow.
    space: String,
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
    bidi: Bidi,
    inlines: Vec<BoxId>,
}

impl Open {
    fn new(id: BoxId, kind: Kind, is_missing: bool) -> Self {
        Self {
            id,
            kind,
            is_missing,
            space: String::new(),
            blocks: Vec::new(),
            looked_at: 0,
            has_block: false,
            lines: Lines::default(),
            after_space: true,
            owners: Vec::new(),
            bidi: Bidi::default(),
            inlines: Vec::new(),
        }
    }
}

/// What a node was, for when all in it is done.
enum Entered {
    /// It has a box of its own with blocks or lines.
    Container(BoxId),
    /// It has an inline box.
    Inline(BoxId),
    /// It has no box, but this one for its style.
    Contents(BoxId),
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
            is_in_inline: false,
            is_item: false,
            is_in_cell: false,
            spans: (1, 1),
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
        let kind = Kind::around(container.style.boxes.display);
        let mut open = Open::new(id, kind, false);
        open.bidi = Bidi::of_block(id, &container.style);
        let mut builder = Builder {
            source,
            tree: self,
            changed,
            now,
            open: vec![open],
            outdated,
        };
        builder.walk(node.unwrap_or(source.document.root()))?;
        builder.finish_to(id)?;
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
                    let is_replaced = is_replaced.is_some_and(|b| {
                        matches!(b.content, Content::Replaced(_)) || b.spans != (1, 1)
                    });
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
        // The characters that stand for `unicode-bidi` are those of a direction.
        let has_other_codes = old.style.boxes.unicode_bidi != UnicodeBidi::Normal
            && old.style.direction.direction != new.computed.direction.direction;
        if impact == Impact::Boxes || has_other_codes || (is_inline && impact == Impact::Layout) {
            return Impact::Boxes;
        }
        // Missing parts of tables have their style from the element that they are in.
        let around = if is_inline { old.parent } else { Some(id) };
        if impact != Impact::None && around.is_some_and(|id| self.has_missing_parts(id)) {
            return Impact::Boxes;
        }
        let Some(old) = self.get_mut(id) else {
            return Impact::Boxes;
        };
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

    /// Whether parts of tables were missing in a box, also around or in its lines.
    fn has_missing_parts(&self, id: BoxId) -> bool {
        let inside = |id: BoxId| {
            let boxes = self.get(id).map(|b| b.content.boxes()).unwrap_or_default();
            boxes.into_iter().filter_map(|id| Some((id, self.get(id)?)))
        };
        inside(id).any(|(id, child)| {
            is_missing_part(child)
                || child.node.is_none() && inside(id).any(|(_, child)| is_missing_part(child))
        })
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
                    Entered::Container(id) => self.finish_to(id)?,
                    Entered::Inline(id) => {
                        while self.open.last().is_some_and(|open| {
                            open.is_missing && open.owners.iter().all(|(owner, _)| *owner != id)
                        }) {
                            self.end_missing()?;
                        }
                        self.close_inline(id);
                    }
                    Entered::Contents(id) => {
                        for open in self.open.iter_mut().rev() {
                            let at = open.owners.iter().rposition(|(owner, _)| *owner == id);
                            if let Some(at) = at {
                                open.owners.truncate(at);
                                break;
                            }
                            if !open.is_missing {
                                break;
                            }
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
                let is_blank = text.chars().all(|c| c.is_ascii_whitespace());
                let open = self.open.last_mut();
                if let Some(open) = open.filter(|open| open.kind.is_structure()) {
                    if is_blank {
                        // Between the parts of a table it does not count.
                        open.space.push_str(text);
                        return Ok(None);
                    }
                    if !self.make_room(Kind::Flow)? {
                        return Ok(None);
                    }
                }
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
                return Ok(Some(Entered::Contents(id)));
            }
            Display::Box {
                outside, inside, ..
            } => outside == Outside::Inline && inside == Inside::Flow,
            Display::Table(_) => matches!(special, Some(Special::Replaced(_))),
        };
        // An image is never a part of a table.
        let kind = match special {
            Some(Special::Replaced(_) | Special::LineBreak) => Kind::Flow,
            _ => Kind::of(style.boxes.display),
        };
        if !self.make_room(kind)? {
            return Ok(None);
        }
        let spans = match special {
            Some(Special::Cell { columns, rows }) if kind == Kind::Cell => (columns, rows),
            Some(Special::Columns(columns)) if matches!(kind, Kind::Column | Kind::ColumnGroup) => {
                (columns, 1)
            }
            _ => (1, 1),
        };
        match special {
            Some(Special::LineBreak) => {
                if let Some(open) = self.open.last_mut() {
                    let id = open.owners.last().map_or(open.id, |(id, _)| *id);
                    let range = open.lines.mark('\n');
                    open.bidi.end();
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
            _ if is_inline => {
                let content = Content::Inline;
                let id = self.create(style.clone(), Some(node), content)?;
                if let Some(open) = self.open.last_mut() {
                    let outside = open.owners.last().map_or(open.id, |(id, _)| *id);
                    open.bidi.open(id, outside, style, &open.lines);
                    open.lines.items.push(Item::Open { id, is_first: true });
                    open.owners.push((id, true));
                    open.inlines.push(id);
                }
                Ok(Some(Entered::Inline(id)))
            }
            _ => {
                if let Some(id) = self.reuse(node) {
                    self.place(id, style)?;
                    return Ok(None);
                }
                let id = self.create(style.clone(), Some(node), Content::Blocks(Vec::new()))?;
                if let Some(new) = self.tree.get_mut(id) {
                    new.spans = spans;
                }
                self.place(id, style)?;
                let kind = Kind::around(style.boxes.display);
                let mut open = Open::new(id, kind, false);
                open.bidi = Bidi::of_block(id, style);
                self.open.push(open);
                Ok(Some(Entered::Container(id)))
            }
        }
    }

    /// CSS Tables 3 §2.2.1: makes the innermost open box one that can take such a child. It
    /// ends parts that were missing before, or adds others. If the child cannot be there at
    /// all, it is left out.
    fn make_room(&mut self, child: Kind) -> Result<bool, LimitReached> {
        // One that is open already, if only missing parts are inside it.
        let mut depth = 0_usize;
        for open in self.open.iter().rev() {
            if open.kind.takes(child) {
                for _ in 0..depth {
                    self.end_missing()?;
                }
                return Ok(true);
            }
            // An inline box in it goes on.
            if !open.is_missing || open.owners.iter().any(|(_, is_box)| *is_box) {
                break;
            }
            depth = depth.saturating_add(1);
        }
        while let Some(open) = self.open.last() {
            if open.kind.takes(child) {
                return Ok(true);
            }
            let part = match open.kind {
                Kind::Column | Kind::ColumnGroup => return Ok(false),
                Kind::Table | Kind::RowGroup => Display::Table(TablePart::Row),
                Kind::Row => Display::Table(TablePart::Cell),
                Kind::Flow | Kind::Cell | Kind::Caption => {
                    let is_inline = open.owners.iter().any(|(_, is_box)| *is_box);
                    Display::Box {
                        outside: if is_inline {
                            Outside::Inline
                        } else {
                            Outside::Block
                        },
                        inside: Inside::Table,
                        is_list_item: false,
                    }
                }
            };
            let owner = open.owners.last().map_or(open.id, |(id, _)| *id);
            let style = self.tree.get(owner).map(|b| missing(&b.style, part));
            let style = style.unwrap_or_default();
            let id = self.create(style.clone(), None, Content::Blocks(Vec::new()))?;
            self.place(id, &style)?;
            self.open.push(Open::new(id, Kind::around(part), true));
        }
        Ok(true)
    }

    /// Ends the innermost open box, which was missing. White space at its end is that of
    /// the box around it.
    fn end_missing(&mut self) -> Result<(), LimitReached> {
        let space = self
            .open
            .last_mut()
            .map(|open| std::mem::take(&mut open.space));
        self.finish()?;
        let Some(space) = space.filter(|space| !space.is_empty()) else {
            return Ok(());
        };
        if let Some(open) = self.open.last_mut().filter(|open| open.kind.is_structure()) {
            open.space.push_str(&space);
        } else {
            self.add_text(&space);
        }
        Ok(())
    }

    /// Ends the open boxes up to this one.
    fn finish_to(&mut self, id: BoxId) -> Result<(), LimitReached> {
        while self
            .open
            .last()
            .is_some_and(|open| open.is_missing && open.id != id)
        {
            self.end_missing()?;
        }
        self.finish()
    }

    /// The box that an element has already, if it can stay as it is.
    fn reuse(&mut self, node: NodeId) -> Option<BoxId> {
        if self.changed.contains(&node) {
            return None;
        }
        let id = self.tree.of(node)?;
        let parent = self.open.last().map(|open| open.id);
        let is_in_cell = self.is_in_cell();
        let found = self.tree.get_mut(id)?;
        // How wide tables in a cell are is another question than outside of one.
        if matches!(found.content, Content::Inline) || found.is_in_cell != is_in_cell {
            return None;
        }
        found.built = self.now;
        found.parent = parent;
        let (inside, is_item) = (self.inside(), self.has_items());
        let is_in_inline = self.is_in_inline();
        let found = self.tree.get_mut(id)?;
        found.is_in_inline = is_in_inline;
        if (found.is_item, found.inside) != (is_item, inside) {
            // Its answers were for another kind of box, or for another place.
            (found.is_item, found.inside) = (is_item, inside);
            self.outdated.boxes.push(id);
        }
        Some(id)
    }

    fn is_in_inline(&self) -> bool {
        let owners = self.open.last().map(|open| &open.owners);
        owners.is_some_and(|owners| owners.iter().any(|(_, is_box)| *is_box))
    }

    fn is_in_cell(&self) -> bool {
        let parent = self.open.last().and_then(|open| self.tree.get(open.id));
        parent.is_some_and(|b| b.is_in_cell || b.part() == Some(TablePart::Cell))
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
            is_in_inline: self.is_in_inline(),
            is_in_cell: self.is_in_cell(),
            spans: (1, 1),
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
            }
        );
        let is_structure = self
            .open
            .last()
            .is_some_and(|open| open.kind.is_structure());
        if is_structure {
            if let Some(open) = self.open.last_mut() {
                open.space.clear();
                open.blocks.push(id);
            }
        } else if self.has_items() {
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
            open.bidi.begin(&mut open.lines);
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
        if !open.bidi.is_empty() {
            let mut collapsed = String::new();
            white_space::add(&mut collapsed, text, mode, &mut open.after_space);
            open.bidi.add_text(&collapsed, id, &mut open.lines);
            return;
        }
        let start = open.lines.text.len();
        white_space::add(&mut open.lines.text, text, mode, &mut open.after_space);
        let range = start..open.lines.text.len();
        if !range.is_empty() {
            open.lines.items.push(Item::Text { id, range });
        }
    }

    fn close_inline(&mut self, id: BoxId) {
        // An empty one with edges has a place among the text around it.
        let has_edge = self.has_edge(id, true) || self.has_edge(id, false);
        if let Some(open) = self.open.last_mut() {
            if has_edge {
                open.bidi.begin(&mut open.lines);
            }
            open.owners.pop();
            open.lines.items.push(Item::Close { id, is_last: true });
            open.bidi.close(id, &mut open.lines);
        }
    }

    /// Ends the lines so far, because a block comes, or because the box ends. If there
    /// are any, they get a block of their own.
    fn end_lines(&mut self) -> Result<(), LimitReached> {
        let Some(mut open) = self.open.pop() else {
            return Ok(());
        };
        let mut lines = std::mem::take(&mut open.lines);
        open.bidi.end();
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
            Item::Text { .. } | Item::Controls { .. } | Item::Atom { .. } | Item::Break { .. } => {
                true
            }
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
        let is_structure = self
            .open
            .last()
            .is_some_and(|open| open.kind.is_structure());
        let has_blocks = has_blocks || is_structure || self.has_items();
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

/// Whether it is a part of a table, or all of one, that no element is for.
fn is_missing_part(found: &LayoutBox) -> bool {
    let display = found.style.boxes.display;
    found.node.is_none()
        && (Kind::around(display).is_structure() || Kind::of(display) != Kind::Flow)
}

/// The style of a part of a table that was missing, in a box with this one.
fn missing(style: &Computed, display: Display) -> Computed {
    let mut style = style.anonymous();
    style.boxes = Arc::new(BoxStyle {
        display,
        ..BoxStyle::default()
    });
    style
}

/// Whether there is only white space, which makes no item.
fn is_blank(lines: &Lines) -> bool {
    let is_text = |item: &Item| matches!(item, Item::Text { .. });
    lines.items.iter().all(is_text) && lines.text.chars().all(|c| c.is_ascii_whitespace())
}
