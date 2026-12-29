use std::collections::HashMap;
use std::ops::Range;

use otf_browser_dom::{Document, NodeId};
use otf_browser_style::values::{
    Display, Float, Inside, Outside, Overflow, Position, Size, TablePart, TextDirection,
};
use otf_browser_style::{Computed, Style};

use crate::flex;
use crate::sizes::scrolls;

/// What boxes are made from.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    /// The document.
    pub document: &'a Document,
    /// The style of each element. One without a style has no box, nor has what is in it.
    pub style: &'a dyn Fn(NodeId) -> Option<&'a Style>,
    /// What an element is, if it is not laid out as its style alone says.
    pub special: &'a dyn Fn(NodeId) -> Option<Special>,
    /// The element whose `overflow` is that of the window, and not its own.
    pub scrolls_window: Option<NodeId>,
}

/// An element that is laid out in a way of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Special {
    /// An image, or something else that comes from outside, and is of this size.
    Replaced(Natural),
    /// It ends the line.
    LineBreak,
    /// A cell of a table that takes several columns and rows. No rows mean all that follow
    /// in its group. It only counts for a box that is a cell.
    Cell {
        /// How many columns.
        columns: u32,
        /// How many rows.
        rows: u32,
    },
    /// It describes so many columns of a table. It only counts for a box that does that.
    Columns(u32),
}

/// The size that something has on its own, in CSS pixels, so far as it has one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Natural {
    /// Its width.
    pub width: Option<f64>,
    /// Its height.
    pub height: Option<f64>,
    /// Its width for a height of 1.
    pub ratio: Option<f64>,
}

/// Names a box of a [`BoxTree`], as long as it exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BoxId(pub(crate) u32);

/// Something to lay out.
#[derive(Clone, Debug)]
pub struct LayoutBox {
    /// How it looks.
    pub style: Computed,
    /// The element that it is for. A box without one was only needed for the layout.
    pub node: Option<NodeId>,
    /// The box that has to be laid out again if this one is. For one in a line, that is
    /// the one with the lines.
    pub(crate) parent: Option<BoxId>,
    pub(crate) content: Content,
    /// The inline boxes in its lines, and in those of the boxes that it needed for them.
    pub(crate) inlines: Vec<BoxId>,
    /// Whether it is the window or the root element.
    pub(crate) is_page: bool,
    /// The innermost inline box with a `position` that it is in, in the same lines.
    pub(crate) inside: Option<BoxId>,
    /// Whether its `overflow` is that of the window, and not its own.
    pub(crate) scrolls_window: bool,
    /// Whether it is an item of a flexbox or grid. Then it does not float.
    pub(crate) is_item: bool,
    /// Whether it is a block in an inline box, which it cuts.
    pub(crate) is_in_inline: bool,
    /// Whether it is somewhere in a cell of a table.
    pub(crate) is_in_cell: bool,
    /// How many columns and rows of a table it is for.
    pub(crate) spans: (u32, u32),
    /// The last time of building when it was made or used.
    pub(crate) built: u64,
}

/// What is in a box.
#[derive(Clone, Debug)]
pub(crate) enum Content {
    /// Boxes below each other.
    Blocks(Vec<BoxId>),
    /// Text, and what stands between it.
    Lines(Lines),
    /// Something of a size of its own.
    Replaced(Natural),
    /// Part of the lines of the box around it. If a block has cut it, it is in several.
    Inline,
}

/// What stands in lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Lines {
    /// All the text, with white space collapsed, and [`OBJECT`](crate::text::OBJECT) for
    /// each `Atom`.
    pub text: String,
    pub items: Vec<Item>,
}

impl Lines {
    /// Adds a character that stands for something, and gives its place.
    pub(crate) fn mark(&mut self, character: char) -> Range<usize> {
        let start = self.text.len();
        self.text.push(character);
        start..self.text.len()
    }
}

/// One thing in a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    /// An inline box begins. If it is not the first piece, a block has cut it.
    Open { id: BoxId, is_first: bool },
    /// An inline box ends.
    Close { id: BoxId, is_last: bool },
    /// Text in the style of a box.
    Text { id: BoxId, range: Range<usize> },
    /// Characters that stand for the `unicode-bidi` of a box, in the style of another.
    Controls { id: BoxId, range: Range<usize> },
    /// A box that stands in the line like a letter.
    Atom { id: BoxId, range: Range<usize> },
    /// A floating or absolutely positioned box, whose place depends on the line.
    Apart(BoxId),
    /// The line ends here.
    Break { id: BoxId, range: Range<usize> },
}

impl Item {
    pub(crate) fn id(&self) -> BoxId {
        match self {
            Self::Open { id, .. } | Self::Close { id, .. } | Self::Text { id, .. } => *id,
            Self::Atom { id, .. } | Self::Break { id, .. } | Self::Controls { id, .. } => *id,
            Self::Apart(id) => *id,
        }
    }
}

/// All the boxes of a page.
#[derive(Debug)]
pub struct BoxTree {
    pub(crate) boxes: Vec<Option<LayoutBox>>,
    pub(crate) free: Vec<BoxId>,
    pub(crate) by_node: HashMap<NodeId, BoxId>,
    pub(crate) scrolls_window: Option<NodeId>,
    /// The window.
    pub(crate) root: BoxId,
}

impl BoxTree {
    /// A box, if there still is one.
    #[must_use]
    pub fn get(&self, id: BoxId) -> Option<&LayoutBox> {
        self.boxes.get(usize::try_from(id.0).ok()?)?.as_ref()
    }

    pub(crate) fn get_mut(&mut self, id: BoxId) -> Option<&mut LayoutBox> {
        self.boxes.get_mut(usize::try_from(id.0).ok()?)?.as_mut()
    }

    /// The box of an element.
    #[must_use]
    pub fn of(&self, node: NodeId) -> Option<BoxId> {
        self.by_node.get(&node).copied()
    }

    /// All boxes in the order of the document, or in the `order` of a flexbox or grid, each
    /// after the one that it is in. That is the innermost one, inline or not.
    #[must_use]
    pub fn in_order(&self) -> Vec<(BoxId, Option<BoxId>)> {
        let mut found = Vec::with_capacity(self.count());
        let mut rest = vec![self.root];
        while let Some(id) = rest.pop() {
            let Some(one) = self.get(id) else {
                continue;
            };
            found.push((id, one.inside.or(one.parent)));
            let start = rest.len();
            match &one.content {
                Content::Blocks(blocks) => rest.extend(blocks),
                Content::Lines(lines) => {
                    rest.extend(lines.items.iter().filter_map(|item| match item {
                        Item::Open { id, is_first: true }
                        | Item::Atom { id, .. }
                        | Item::Apart(id) => Some(*id),
                        _ => None,
                    }))
                }
                Content::Replaced(_) | Content::Inline => {}
            }
            if let Some(children) = rest.get_mut(start..) {
                if one.is_flexbox() || one.is_grid() {
                    children.sort_by_key(|id| self.get(*id).map_or(0, |b| b.style.flex.order));
                }
                children.reverse();
            }
        }
        found
    }

    /// How many there are.
    #[must_use]
    pub fn count(&self) -> usize {
        self.boxes.len().saturating_sub(self.free.len())
    }
}

impl LayoutBox {
    /// The innermost inline box with a `position` that it is in, in the same lines. What is
    /// in an inline box is beside it in the fragments, and not in it.
    #[must_use]
    pub fn inside(&self) -> Option<BoxId> {
        self.inside
    }

    /// Whether it is an item of a flexbox or grid.
    #[must_use]
    pub fn is_item(&self) -> bool {
        self.is_item
    }

    /// Whether it is a part of the lines around it, as the box of a `<span>` is.
    #[must_use]
    pub fn is_inline(&self) -> bool {
        matches!(self.content, Content::Inline)
    }

    /// Whether it stands in a line like a letter.
    #[must_use]
    pub fn is_atom(&self) -> bool {
        let is_inline = matches!(
            self.style.boxes.display,
            Display::Box {
                outside: Outside::Inline,
                ..
            }
        );
        is_inline && !self.is_inline() && !self.is_item && !self.is_apart()
    }

    /// Whether it does not stand where the boxes before it end.
    pub(crate) fn is_apart(&self) -> bool {
        self.is_positioned() || self.style.boxes.float != Float::None && !self.is_item
    }

    /// Whether it is absolutely positioned.
    pub(crate) fn is_positioned(&self) -> bool {
        let position = self.style.boxes.position;
        matches!(position, Position::Absolute | Position::Fixed)
    }

    /// Whether what is in it is laid out as a flexbox.
    pub(crate) fn is_flexbox(&self) -> bool {
        self.has_items_in(Inside::Flex)
    }

    /// The same for a table.
    pub(crate) fn is_table(&self) -> bool {
        self.has_items_in(Inside::Table)
    }

    /// Which part of a table it is.
    pub(crate) fn part(&self) -> Option<TablePart> {
        match self.style.boxes.display {
            Display::Table(part) if !matches!(self.content, Content::Replaced(_)) => Some(part),
            _ => None,
        }
    }

    /// The same for a grid.
    pub(crate) fn is_grid(&self) -> bool {
        self.has_items_in(Inside::Grid)
    }

    fn has_items_in(&self, kind: Inside) -> bool {
        let inside = match self.style.boxes.display {
            Display::Box { inside, .. } => Some(inside),
            _ => None,
        };
        inside == Some(kind) && matches!(self.content, Content::Blocks(_))
    }

    /// Whether its answers can depend on the height of what is around it.
    pub(crate) fn uses_height_around(&self) -> bool {
        let boxes = &self.style.boxes;
        let is_open = |size: &Size| match size {
            Size::Length(length) => length.has_percent(),
            Size::Stretch => true,
            _ => false,
        };
        // Blocks that are only there for lines hand it on.
        self.node.is_none()
            || is_open(&boxes.height)
            || is_open(&boxes.min_height)
            || is_open(&boxes.max_height)
    }

    /// Whether how wide its content is can depend on the width of what is around it: a grid
    /// that repeats columns as often as there is room, in a percentage of that.
    pub(crate) fn uses_width_around(&self) -> bool {
        let boxes = &self.style.boxes;
        let is_open = |size: &Size| matches!(size, Size::Length(length) if length.has_percent());
        self.is_grid()
            && self.style.grid.columns.repeats_to_fill()
            && (is_open(&boxes.width)
                || is_open(&boxes.min_width)
                || is_open(&boxes.max_width)
                || boxes.padding_left.has_percent()
                || boxes.padding_right.has_percent())
    }

    /// Whether text in it runs from right to left.
    pub(crate) fn is_rtl(&self) -> bool {
        self.style.direction.direction == TextDirection::Rtl
    }

    /// Whether what is in it can be scrolled, by the user or a script.
    #[must_use]
    pub fn scrolls(&self) -> bool {
        let boxes = &self.style.boxes;
        !self.scrolls_window && (scrolls(boxes.overflow_x) || scrolls(boxes.overflow_y))
    }

    /// Whether what is in it begins on the right, and at the bottom. What sticks out there
    /// cannot be scrolled to, but what sticks out on the other side can.
    #[must_use]
    pub fn begins(&self) -> (bool, bool) {
        if self.is_flexbox() {
            flex::begins(self)
        } else {
            (self.is_rtl(), false)
        }
    }

    /// Whether what sticks out of it is seen: to the sides, and above and below.
    #[must_use]
    pub fn lets_out(&self) -> (bool, bool) {
        let is_visible = |overflow| self.scrolls_window || overflow == Overflow::Visible;
        let boxes = &self.style.boxes;
        (is_visible(boxes.overflow_x), is_visible(boxes.overflow_y))
    }

    /// Whether margins and floats end at its edge.
    pub(crate) fn is_independent(&self) -> bool {
        let boxes = &self.style.boxes;
        let is_flow = matches!(
            boxes.display,
            Display::Box {
                inside: Inside::Flow,
                ..
            }
        );
        matches!(self.content, Content::Replaced(_))
            || self.is_page
            || !is_flow
            || self.scrolls()
            || self.is_apart()
            || self.is_item
    }
}
