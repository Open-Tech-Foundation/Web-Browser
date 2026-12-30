//! What is drawn before what: CSS 2 Appendix E.
//!
//! The page is gone through once, and each part is put in the list of its stack. The lists
//! are then read in the order of the standard. Nothing here calls itself: a page decides how
//! many boxes are inside each other.

use std::collections::HashMap;

use otf_browser_layout::{BoxId, BoxTree, Fragment, LayoutBox, Length, Point};
use otf_browser_style::values::{
    Color, Display, EmptyCells, Float, Inside, Overflow, Position, TablePart, TextDirection, ZIndex,
};

/// Left, top, right and bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    pub left: Length,
    pub top: Length,
    pub right: Length,
    pub bottom: Length,
}

impl Area {
    pub(crate) fn within(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }
}

/// A box or text to draw.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Part<'a> {
    pub fragment: &'a Fragment,
    pub source: &'a LayoutBox,
    pub at: Point,
    /// What is seen of it.
    pub clip: Area,
    /// If it is a row or another part of a table, the cell where its background is. That is
    /// all that is drawn of it.
    pub cell: Option<Area>,
}

/// The parts of a table that a cell is in, from the inside.
#[derive(Clone, Copy)]
struct Behind<'a> {
    part: Part<'a>,
    /// The one around it, by its number.
    around: Option<usize>,
}

/// The groups of columns of a table, and its columns, each from left to right. Only those
/// that are drawn are here.
struct Columns<'a> {
    groups: Vec<Part<'a>>,
    single: Vec<Part<'a>>,
}

/// What is drawn next.
#[derive(Clone, Copy, Debug)]
enum Next<'a> {
    Part(Part<'a>),
    Stack(usize),
}

/// What is drawn together, with nothing of other stacks between.
#[derive(Debug, Default)]
struct Stack<'a> {
    /// Its `z-index`, and where it is in the document.
    place: (i32, usize),
    own: Vec<Next<'a>>,
    blocks: Vec<Next<'a>>,
    floats: Vec<Next<'a>>,
    lines: Vec<Next<'a>>,
    /// Those with a `z-index` or a `position`.
    placed: Vec<usize>,
}

/// Which way a box makes a stack.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// It does not.
    None,
    /// One that `z-index` in it does not get out of.
    Real(i32),
    /// It has a `position`, but what is in it has places of its own in the stack around it.
    Placed,
    Float,
    /// It is drawn at once, where it stands.
    Atom,
}

fn kind(source: &LayoutBox) -> Kind {
    let boxes = &source.style.boxes;
    let is_placed = boxes.position != Position::Static;
    match boxes.z_index {
        ZIndex::Index(index) if is_placed || source.is_item() => Kind::Real(index),
        _ if matches!(boxes.position, Position::Fixed | Position::Sticky) => Kind::Real(0),
        _ if is_placed => Kind::Placed,
        _ if source.is_item() || source.is_atom() => Kind::Atom,
        _ if boxes.float != Float::None && !source.is_inline() => Kind::Float,
        _ => Kind::None,
    }
}

struct Order<'a> {
    boxes: &'a BoxTree,
    /// Where each box is in the document, and the box of the stack that it is in.
    around: HashMap<BoxId, (usize, Option<BoxId>)>,
    stacks: Vec<Stack<'a>>,
    of: HashMap<BoxId, usize>,
}

/// Everything that can be seen in an area, in the order of drawing.
pub(crate) fn in_order<'a>(boxes: &'a BoxTree, page: &'a Fragment, view: Area) -> Vec<Part<'a>> {
    let mut around: HashMap<BoxId, (usize, Option<BoxId>)> = HashMap::new();
    for (place, (id, parent)) in boxes.in_order().into_iter().enumerate() {
        let stack = parent.and_then(|parent| {
            let is_real = matches!(kind(boxes.get(parent)?), Kind::Real(_));
            if is_real {
                Some(parent)
            } else {
                around.get(&parent)?.1
            }
        });
        around.insert(id, (place, stack));
    }
    let mut order = Order {
        boxes,
        around,
        stacks: vec![Stack::default()],
        of: HashMap::new(),
    };
    order.sort(page, view);
    order.read()
}

impl<'a> Order<'a> {
    /// The stack of a box that makes one, in the one around it.
    fn stack(&mut self, id: BoxId, source: &LayoutBox, current: usize) -> Option<usize> {
        let kind = kind(source);
        if kind == Kind::None {
            return None;
        }
        if let Some(stack) = self.of.get(&id) {
            return Some(*stack);
        }
        let (place, around) = self.around.get(&id).copied().unwrap_or_default();
        let index = match kind {
            Kind::Real(index) => index,
            _ => 0,
        };
        let new = self.stacks.len();
        self.stacks.push(Stack {
            place: (index, place),
            ..Stack::default()
        });
        self.of.insert(id, new);
        let is_placed = matches!(kind, Kind::Real(_) | Kind::Placed);
        // One with `position: fixed` is in the fragment of the page, but not in its stack.
        let holder = if is_placed {
            match around {
                Some(around) => self.around_stack(around),
                None => 0,
            }
        } else {
            current
        };
        if let Some(holder) = self.stacks.get_mut(holder) {
            match kind {
                Kind::Float => holder.floats.push(Next::Stack(new)),
                Kind::Atom => holder.lines.push(Next::Stack(new)),
                _ => holder.placed.push(new),
            }
        }
        Some(new)
    }

    /// The stack of a box that has a real one. It can come after what is in it, if that is
    /// fixed. Then all those around it are made first, from the outside.
    fn around_stack(&mut self, id: BoxId) -> usize {
        let mut missing = Vec::new();
        let mut next = Some(id);
        while let Some(id) = next.filter(|id| !self.of.contains_key(id)) {
            missing.push(id);
            next = self.around.get(&id).and_then(|(_, around)| *around);
        }
        let mut holder = next.and_then(|id| self.of.get(&id)).copied().unwrap_or(0);
        for id in missing.into_iter().rev() {
            let place = self.around.get(&id).map_or(0, |(place, _)| *place);
            let index = match self.boxes.get(id).map(kind) {
                Some(Kind::Real(index)) => index,
                _ => 0,
            };
            let new = self.stacks.len();
            self.stacks.push(Stack {
                place: (index, place),
                ..Stack::default()
            });
            self.of.insert(id, new);
            if let Some(holder) = self.stacks.get_mut(holder) {
                holder.placed.push(new);
            }
            holder = new;
        }
        holder
    }

    fn sort(&mut self, page: &'a Fragment, view: Area) {
        let mut behind: Vec<Behind<'a>> = Vec::new();
        let mut tables: Vec<Columns<'a>> = Vec::new();
        let mut rest = vec![(page, Point::default(), view, 0, Table::default())];
        while let Some((fragment, at, clip, current, mut table)) = rest.pop() {
            let id = fragment.source;
            let Some(source) = self.boxes.get(id) else {
                continue;
            };
            let is_text = fragment.text.is_some();
            // What is in an inline box is beside it here, but in its stack.
            let current = match source.inside() {
                Some(inside) => match self.boxes.get(inside) {
                    Some(around) => self.stack(inside, around, current).unwrap_or(current),
                    None => current,
                },
                None => current,
            };
            // Text has the box that it is in as its source. If that is a block, this is in it.
            let makes_one = !is_text || source.is_inline();
            let own = makes_one.then(|| self.stack(id, source, current)).flatten();
            let index = own.unwrap_or(current);
            let part = Part {
                fragment,
                source,
                at,
                clip,
                cell: None,
            };
            let table_part = match source.style.boxes.display {
                Display::Table(part) if !is_text => Some(part),
                _ => None,
            };
            match table_part {
                Some(TablePart::Cell) => {
                    self.backgrounds(&part, table, (&tables, &behind), current);
                    table = Table::default();
                }
                Some(TablePart::Caption) | None => {
                    table = Table::default();
                    if is_table(source) && !is_text {
                        table.columns = Some(tables.len());
                        tables.push(Columns::of(self.boxes, &part));
                    }
                }
                Some(_) => {
                    if has_background(source) {
                        behind.push(Behind {
                            part,
                            around: table.behind,
                        });
                        table.behind = behind.len().checked_sub(1);
                    }
                }
            }
            let is_drawn = matches!(
                table_part,
                None | Some(TablePart::Cell | TablePart::Caption)
            );
            if let Some(stack) = self.stacks.get_mut(index).filter(|_| is_drawn) {
                let list = if is_text || (source.is_inline() && kind(source) == Kind::Placed) {
                    &mut stack.lines
                } else if own.is_some() {
                    &mut stack.own
                } else if source.is_inline() {
                    &mut stack.lines
                } else {
                    &mut stack.blocks
                };
                list.push(Next::Part(part));
            }
            let inside = clip.within(clip_of(fragment, source, at, clip));
            for placed in fragment.children.iter().rev() {
                let at = Point {
                    x: at.x + placed.at.x,
                    y: at.y + placed.at.y,
                };
                rest.push((&placed.fragment, at, inside, index, table));
            }
        }
    }

    /// The backgrounds of the parts of a table that a cell begins in, over all of the cell
    /// and nowhere else (CSS 2 §17.5.1).
    fn backgrounds(
        &mut self,
        cell: &Part<'a>,
        table: Table,
        (tables, behind): (&[Columns<'a>], &[Behind<'a>]),
        current: usize,
    ) {
        if is_hidden_cell(cell.fragment, cell.source) {
            return;
        }
        let area = border_area(cell.fragment, cell.at);
        let mut found = Vec::new();
        let mut next = table.behind;
        while let Some(one) = next.and_then(|at| behind.get(at)) {
            found.push(one.part);
            next = one.around;
        }
        let columns = table.columns.and_then(|at| tables.get(at));
        if let Some(columns) = columns {
            found.extend(columns.around(area, cell.source));
        }
        if let Some(stack) = self.stacks.get_mut(current) {
            let parts = found.into_iter().rev().map(|part| {
                Next::Part(Part {
                    clip: cell.clip,
                    cell: Some(area),
                    ..part
                })
            });
            stack.blocks.extend(parts);
        }
    }

    fn read(mut self) -> Vec<Part<'a>> {
        let mut found = Vec::new();
        let mut rest = vec![Next::Stack(0)];
        while let Some(next) = rest.pop() {
            let index = match next {
                Next::Part(part) => {
                    found.push(part);
                    continue;
                }
                Next::Stack(index) => index,
            };
            let Some(stack) = self.stacks.get_mut(index).map(std::mem::take) else {
                continue;
            };
            let place = |stack: &usize| self.stacks.get(*stack).map(|stack| stack.place);
            let mut placed: Vec<_> = stack.placed.iter().map(|s| (place(s), *s)).collect();
            placed.sort_unstable();
            let below = placed.partition_point(|(place, _)| place.is_some_and(|(z, _)| z < 0));
            let (below, above) = placed.split_at_checked(below).unwrap_or_default();
            // The last one is read first.
            rest.extend(above.iter().rev().map(|(_, stack)| Next::Stack(*stack)));
            rest.extend(stack.lines.into_iter().rev());
            rest.extend(stack.floats.into_iter().rev());
            rest.extend(stack.blocks.into_iter().rev());
            rest.extend(below.iter().rev().map(|(_, stack)| Next::Stack(*stack)));
            rest.extend(stack.own.into_iter().rev());
        }
        found
    }
}

/// What a cell needs to know of its table: the number of its columns, and that of the
/// innermost part that it is in.
#[derive(Clone, Copy, Default)]
struct Table {
    columns: Option<usize>,
    behind: Option<usize>,
}

impl<'a> Columns<'a> {
    fn of(boxes: &'a BoxTree, table: &Part<'a>) -> Self {
        let (mut groups, mut single) = (Vec::new(), Vec::new());
        let mut add = |fragment: &'a Fragment, at: Point| {
            let source = boxes.get(fragment.source)?;
            let list = match source.style.boxes.display {
                Display::Table(TablePart::Column) => &mut single,
                Display::Table(TablePart::ColumnGroup) => &mut groups,
                _ => return None,
            };
            if has_background(source) {
                list.push(Part {
                    fragment,
                    source,
                    at,
                    clip: table.clip,
                    cell: None,
                });
            }
            Some(())
        };
        for group in &table.fragment.children {
            let at = Point {
                x: table.at.x + group.at.x,
                y: table.at.y + group.at.y,
            };
            if add(&group.fragment, at).is_some() {
                for column in &group.fragment.children {
                    let at = Point {
                        x: at.x + column.at.x,
                        y: at.y + column.at.y,
                    };
                    add(&column.fragment, at);
                }
            }
        }
        for list in [&mut groups, &mut single] {
            list.sort_by_key(|part| part.at.x);
        }
        Self { groups, single }
    }

    /// Those that a cell begins in, from the inside.
    fn around(&self, cell: Area, source: &LayoutBox) -> Vec<Part<'a>> {
        // A cell begins on the right if the text of its table does.
        let is_rtl = source.style.direction.direction == TextDirection::Rtl;
        let edge = if is_rtl { cell.right } else { cell.left };
        let last = |list: &[Part<'a>]| {
            let before = list.partition_point(|part| {
                let left = part.at.x;
                left < edge || !is_rtl && left == edge
            });
            let part = *list.get(before.checked_sub(1)?)?;
            let right = border_area(part.fragment, part.at).right;
            (edge < right || is_rtl && edge == right).then_some(part)
        };
        [last(&self.single), last(&self.groups)]
            .into_iter()
            .flatten()
            .collect()
    }
}

fn has_background(source: &LayoutBox) -> bool {
    source.style.paint.background_color != Color::TRANSPARENT
}

/// Whether nothing is drawn where a cell is, as it is empty.
pub(crate) fn is_hidden_cell(fragment: &Fragment, source: &LayoutBox) -> bool {
    source.style.boxes.display == Display::Table(TablePart::Cell)
        && source.style.text.empty_cells == EmptyCells::Hide
        && fragment.children.is_empty()
}

/// What is seen of what is in a box: all of `clip`, unless its `overflow` says otherwise.
fn clip_of(fragment: &Fragment, source: &LayoutBox, at: Point, clip: Area) -> Area {
    let is_part = match source.style.boxes.display {
        Display::Table(part) => !matches!(part, TablePart::Cell | TablePart::Caption),
        _ => false,
    };
    if fragment.text.is_some() || source.is_inline() || is_part {
        return clip;
    }
    let (mut across, mut down) = source.lets_out();
    if is_table(source) {
        // A table does not scroll.
        let boxes = &source.style.boxes;
        let cuts = |overflow| matches!(overflow, Overflow::Hidden | Overflow::Clip);
        across |= !cuts(boxes.overflow_x);
        down |= !cuts(boxes.overflow_y);
    }
    let area = border_area(fragment, at);
    let border = &fragment.border;
    let mut inside = clip;
    if !across {
        inside.left = area.left + border.left;
        inside.right = area.right - border.right;
    }
    if !down {
        inside.top = area.top + border.top;
        inside.bottom = area.bottom - border.bottom;
    }
    inside
}

fn is_table(source: &LayoutBox) -> bool {
    let display = source.style.boxes.display;
    matches!(
        display,
        Display::Box {
            inside: Inside::Table,
            ..
        }
    )
}

/// Where a box is, with its borders, but without the captions of a table.
pub(crate) fn border_area(fragment: &Fragment, at: Point) -> Area {
    let (above, below) = fragment.captions;
    Area {
        left: at.x,
        top: at.y + above,
        right: at.x + fragment.size.width,
        bottom: at.y + fragment.size.height - below,
    }
}
