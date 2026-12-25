//! Boxes with a `position`: CSS 2 §9.4.3, §10.3.7, §10.3.8, §10.6.4 and §10.6.5, and CSS
//! Positioned Layout 3.
//!
//! An absolutely positioned box is laid out by the one that it refers to, once the size
//! of that is known. Until then it waits: it goes up in the answers of the boxes around
//! it, with the place that it would have had.

use std::collections::HashMap;

use otf_browser_style::BoxStyle;
use otf_browser_style::values::{self, AlignTo, Alignment, AutoLength, Overflowing, Position};

use crate::block::Inner;
use crate::boxes::{Content, LayoutBox};
use crate::engine::{self, Cx, Room};
use crate::sizes::{self, Edges, margins};
use crate::{BoxId, Fragment, Length, Placed, Point, Sides, Size};

/// A part of a box, margins included, by which it is put somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Anchor {
    /// The left or top edge.
    Start,
    Center,
    /// The right or bottom edge.
    End,
}

/// `justify-self` of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Justify {
    /// Which part of it is where the same part of its room is. If there is none, it is as
    /// wide as the room.
    part: Option<Anchor>,
    /// Whether it must not stick out where text begins.
    is_safe: bool,
}

impl Justify {
    /// CSS Box Alignment 3 §6.1.1. There is none for `normal`.
    pub fn new(cx: &Cx<'_>, child: &LayoutBox, is_rtl: bool) -> Option<Self> {
        let mut own = child.style.flex.justify_self;
        if own.to == AlignTo::Auto {
            // What is around an inline box says nothing of the blocks that cut it, and
            // nothing at all of blocks that are only there for lines.
            let around = child
                .parent
                .filter(|_| !child.is_in_inline && child.node.is_some());
            let around = around.and_then(|id| cx.boxes.get(id));
            own = around
                .filter(|b| b.node.is_some())?
                .style
                .flex
                .justify_items;
        }
        // §4.2: there are no others to share a line with, so these stand in for it.
        let (to, is_safe) = match own.to {
            AlignTo::Baseline => (AlignTo::SelfStart, true),
            AlignTo::LastBaseline => (AlignTo::SelfEnd, true),
            to => (to, own.overflowing == Overflowing::Safe),
        };
        let part = anchor(to, is_rtl, child.is_rtl());
        (part.is_some() || own.to == AlignTo::Stretch).then_some(Self { part, is_safe })
    }

    pub fn stretches(self) -> bool {
        self.part.is_none()
    }

    /// How far its left edge is from that of the room, which has `rest` more than it needs.
    pub fn left(self, rest: Length, is_rtl: bool) -> Length {
        let start = if is_rtl { Anchor::End } else { Anchor::Start };
        let part = self
            .part
            .filter(|_| !self.is_safe || rest >= Length::ZERO)
            .unwrap_or(start);
        match part {
            Anchor::Start => Length::ZERO,
            Anchor::Center => rest.half(),
            Anchor::End => rest,
        }
    }
}

/// CSS Box Alignment 3 §6.1 and §6.2: which part of an absolutely positioned box is put
/// where the same part of its room is. `None` if its style leaves that to the insets.
fn anchor(to: AlignTo, is_rtl: bool, is_own_rtl: bool) -> Option<Anchor> {
    let is_end = match to {
        AlignTo::Auto
        | AlignTo::Normal
        | AlignTo::Stretch
        | AlignTo::SpaceBetween
        | AlignTo::SpaceAround
        | AlignTo::SpaceEvenly => return None,
        AlignTo::Center => return Some(Anchor::Center),
        AlignTo::Start | AlignTo::FlowStart | AlignTo::Baseline => is_rtl,
        AlignTo::End | AlignTo::FlowEnd | AlignTo::LastBaseline => !is_rtl,
        AlignTo::SelfStart => is_own_rtl,
        AlignTo::SelfEnd => !is_own_rtl,
        AlignTo::Left => false,
        AlignTo::Right => true,
    };
    Some(if is_end { Anchor::End } else { Anchor::Start })
}

/// Where a box in a block would be without a `position`: which parts of it are at which
/// place. `across` is from where to where it could be, and `y` is its top. `to_left` is
/// whether it grows that way if its style says nothing of that.
pub(crate) fn static_place(
    cx: &Cx<'_>,
    child: &LayoutBox,
    (across, y): ((Length, Length), Length),
    to_left: bool,
    is_rtl: bool,
) -> (Point, (Anchor, Anchor)) {
    let flex = &child.style.flex;
    // `auto` is what the element around it says. Blocks that were only needed for lines
    // are none.
    let mut around = child.parent.and_then(|id| cx.boxes.get(id));
    if let Some(block) = around.filter(|block| block.node.is_none() && !block.is_page) {
        around = block.parent.and_then(|id| cx.boxes.get(id));
    }
    let or_around = |own: Alignment, of: fn(&LayoutBox) -> Alignment| match own.to {
        AlignTo::Auto => around.map_or(own, of).to,
        to => to,
    };
    let justify = or_around(flex.justify_self, |around| around.style.flex.justify_items);
    let align = or_around(flex.align_self, |around| around.style.flex.align_items);
    let start = if to_left { Anchor::End } else { Anchor::Start };
    let part = anchor(justify, is_rtl, child.is_rtl()).unwrap_or(start);
    let (left, right) = across;
    let x = match part {
        Anchor::Start => left,
        Anchor::Center => left + (right - left).half(),
        Anchor::End => right,
    };
    let down = anchor(align, false, false).unwrap_or(Anchor::Start);
    (Point { x, y }, (part, down))
}

/// An absolutely positioned box that has no place yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Waiting {
    pub id: BoxId,
    /// Where it would be if it had no `position`, from the corner of the box that it
    /// waits in.
    pub at: Point,
    /// Which part of it is there, across and down.
    pub part: (Anchor, Anchor),
    /// Whether it refers to the window.
    is_fixed: bool,
    /// The inline box that it refers to, if it is one.
    pub inline: Option<BoxId>,
    /// The part of a grid that it refers to, if it waits in one.
    pub area: Option<Area>,
}

/// CSS Grid Layout 2 §10.1: a part of a grid for something absolutely positioned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    /// From the corner of the grid: top, right, bottom and left.
    pub edges: [Option<Length>; 4],
    /// Whether the box is right in the grid. Then it is aligned in this part if it has no
    /// insets. The standard says so only of the content of the grid, but the Web Platform
    /// Tests want this.
    pub is_child: bool,
}

impl Waiting {
    pub fn new(id: BoxId, child: &LayoutBox, at: Point, part: (Anchor, Anchor)) -> Self {
        let is_fixed = child.style.boxes.position == Position::Fixed;
        Self {
            id,
            at,
            part,
            is_fixed,
            inline: child.inside.filter(|_| !is_fixed),
            area: None,
        }
    }

    /// The same, seen from the box around the one that it waits in, which is at some place
    /// there.
    pub fn seen_from(mut self, at: Point, holder: &LayoutBox) -> Self {
        self.at.x += at.x;
        self.at.y += at.y;
        self.area = None;
        if !self.is_fixed {
            self.inline = self.inline.or(holder.inside);
        }
        self
    }
}

/// How far a box is moved from its place without changing that of any other. It moves with
/// the inline boxes that it is in.
pub(crate) fn moved(cx: &Cx<'_>, child: &LayoutBox, inner: &Inner) -> Point {
    let mut all = own_move(&child.style.boxes, inner);
    let mut next = child.inside;
    while let Some(inline) = next.and_then(|id| cx.boxes.get(id))
        && !cx.is_over()
    {
        cx.charge(16);
        let by = own_move(&inline.style.boxes, inner);
        all.x += by.x;
        all.y += by.y;
        next = inline.inside;
    }
    all
}

fn own_move(boxes: &BoxStyle, inner: &Inner) -> Point {
    if boxes.position != Position::Relative {
        return Point::default();
    }
    let across = |inset: &AutoLength| match inset {
        AutoLength::Auto => None,
        AutoLength::Length(length) => Some(Length::of(length, inner.width)),
    };
    // A percentage of a height that is not known counts as `auto`.
    let down = |inset: &AutoLength| match inset {
        AutoLength::Length(length) if length.has_percent() => {
            Some(Length::of(length, inner.height?))
        }
        AutoLength::Length(length) => Some(Length::of(length, Length::ZERO)),
        AutoLength::Auto => None,
    };
    let (left, right) = (
        across(&boxes.left),
        across(&boxes.right).map(|right| -right),
    );
    let x = if inner.is_rtl() {
        right.or(left)
    } else {
        left.or(right)
    };
    let y = down(&boxes.top).or_else(|| Some(-down(&boxes.bottom)?));
    Point {
        x: x.unwrap_or_default(),
        y: y.unwrap_or_default(),
    }
}

/// How far a `sticky` box has to be moved from its place, so that it stays in view as far
/// as the box around it allows.
///
/// All places are seen from the same corner, such as that of the box that scrolls, as if
/// nothing was scrolled. `at` is the place of the box, `view` is what is seen of the box
/// that scrolls, without its borders, and `limits` is what the box around the `sticky` one
/// has for its content.
#[must_use]
pub fn stick(
    boxes: &BoxStyle,
    is_rtl: bool,
    (at, size, margin): (Point, Size, Sides),
    view: (Point, Size),
    limits: (Point, Size),
) -> Point {
    if boxes.position != Position::Sticky {
        return Point::default();
    }
    let move_by = |line: Line, view: Length, from: Length, size: Length, room: [Length; 2]| {
        // How far it can go without leaving the box around it.
        let [back, on] = room.map(Length::or_zero);
        let start = line.start.map(|start| view + start);
        let mut end = line.end.map(|end| view + line.all - end);
        // If there is no room for all of it, the end gives way.
        if let (Some(start), Some(end)) = (start, &mut end) {
            *end = (*end).max(start + size);
        }
        let on_by = start.map_or(Length::ZERO, |start| (start - from).or_zero().min(on));
        let back_by = end.map_or(Length::ZERO, |end| (from + size - end).or_zero().min(back));
        on_by - back_by
    };
    let (view_at, view_size) = view;
    let (limits_at, limits_size) = limits;
    let mut across = Line::new(&boxes.left, &boxes.right, view_size.width);
    if is_rtl
        && let (Some(left), Some(right)) = (across.start, across.end)
        && view_size.width - left - right < size.width
    {
        across.start = Some(view_size.width - right - size.width);
    }
    let down = Line::new(&boxes.top, &boxes.bottom, view_size.height);
    let right = limits_at.x + limits_size.width - margin.right;
    let bottom = limits_at.y + limits_size.height - margin.bottom;
    Point {
        x: move_by(
            across,
            view_at.x,
            at.x,
            size.width,
            [at.x - margin.left - limits_at.x, right - at.x - size.width],
        ),
        y: move_by(
            down,
            view_at.y,
            at.y,
            size.height,
            [at.y - margin.top - limits_at.y, bottom - at.y - size.height],
        ),
    }
}

/// What the insets of a box refer to.
#[derive(Clone, Copy, Debug, Default)]
struct Around {
    /// From the corner of the box that lays it out.
    at: Point,
    size: Size,
    is_rtl: bool,
    /// Whether what sticks out of it can be scrolled to, across and down.
    scrolls: (bool, bool),
}

impl Around {
    /// Where the same part of it is as that of a box.
    fn place(&self, (across, down): (Anchor, Anchor)) -> Point {
        let place = |part: Anchor, all: Length| match part {
            Anchor::Start => Length::ZERO,
            Anchor::Center => all.half(),
            Anchor::End => all,
        };
        Point {
            x: self.at.x + place(across, self.size.width),
            y: self.at.y + place(down, self.size.height),
        }
    }

    /// The part between some edges: top, right, bottom and left.
    fn part(self, [top, right, bottom, left]: [Option<Length>; 4]) -> Self {
        let at = Point {
            x: left.unwrap_or(self.at.x),
            y: top.unwrap_or(self.at.y),
        };
        let right = right.unwrap_or(self.at.x + self.size.width);
        let bottom = bottom.unwrap_or(self.at.y + self.size.height);
        Self {
            at,
            size: Size {
                width: (right - at.x).or_zero(),
                height: (bottom - at.y).or_zero(),
            },
            ..self
        }
    }
}

/// Lays out the boxes that waited for a box, and tells how far what is in it reaches.
/// `follows` are the edges of its lines, and `end` is where what is in it ends, from its
/// corner. Gives those that wait for another box still.
pub(crate) async fn complete(
    cx: &Cx<'_>,
    source: &LayoutBox,
    (edges, inner): (&Edges, &Inner),
    fragment: &mut Fragment,
    waiting: Vec<Waiting>,
    (mut follows, end): (Sides, Length),
) -> Vec<Waiting> {
    cx.charge(waiting.len());
    cx.go_on().await;
    let waiting = settle(cx, source, fragment, waiting).await;
    if source.scrolls() {
        // Margins and the padding at the end can be scrolled to, too. They are where the
        // boxes would be without `position`.
        let mut floats = Length::ZERO;
        for child in &fragment.children {
            let Some(of) = cx.boxes.get(child.fragment.source) else {
                continue;
            };
            let is_float = of.is_apart() && !of.is_positioned();
            // Those in lines are beside what follows, and only count by themselves.
            if is_float && matches!(source.content, Content::Lines(_)) {
                continue;
            }
            if is_float {
                let bottom = child.at.y - moved(cx, of, inner).y + child.fragment.size.height;
                floats = floats.max(bottom + child.margin.bottom);
            }
            if !of.is_positioned() && child.fragment.text.is_none() {
                let (hangs_left, hangs_right) = child.fragment.hangs;
                let left = child.at.x - moved(cx, of, inner).x;
                let right = left + child.fragment.size.width - hangs_right;
                let left = left + hangs_left;
                follows.right = follows.right.max(right + child.margin.right);
                follows.left = follows.left.min(left - child.margin.left);
                let top = child.at.y - moved(cx, of, inner).y;
                follows.top = follows.top.min(top - child.margin.top);
            }
        }
        let (at_right, at_bottom) = source.begins();
        follows.bottom = end.max(floats);
        if at_bottom {
            follows.top -= edges.padding.top;
        } else {
            follows.bottom += edges.padding.bottom;
        }
        if at_right {
            follows.left -= edges.padding.left;
        } else {
            follows.right += edges.padding.right;
        }
    }
    fragment.reach = reach(cx, source, fragment, follows);
    waiting
}

/// Lays out the boxes that waited for this one, whose fragment is complete but for them.
/// Gives those that wait for another one still.
async fn settle(
    cx: &Cx<'_>,
    source: &LayoutBox,
    fragment: &mut Fragment,
    waiting: Vec<Waiting>,
) -> Vec<Waiting> {
    if waiting.is_empty() {
        return waiting;
    }
    let is_window = source.parent.is_none();
    let is_own = source.style.boxes.position != Position::Static;
    let own = Around {
        at: Point {
            x: fragment.border.left,
            y: fragment.border.top,
        },
        size: Size {
            width: fragment.size.width - fragment.border.across(),
            height: fragment.size.height - fragment.border.down(),
        },
        is_rtl: source.is_rtl(),
        scrolls: (
            is_window || sizes::scrolls(source.style.boxes.overflow_x),
            is_window || sizes::scrolls(source.style.boxes.overflow_y),
        ),
    };
    // Blocks that were only needed for lines do not count.
    let holds_inlines = source.node.is_some() || source.is_page;
    let has_inline = holds_inlines && waiting.iter().any(|waiting| waiting.inline.is_some());
    let inlines = if has_inline {
        inlines(cx, fragment)
    } else {
        HashMap::new()
    };
    let mut still = Vec::new();
    let mut rest = waiting;
    rest.reverse();
    while let Some(mut waiting) = rest.pop() {
        let Some(child) = cx.boxes.get(waiting.id) else {
            continue;
        };
        let around = match waiting.inline {
            Some(inline) if holds_inlines => {
                // One without any lines is where the box itself would be.
                inlines.get(&inline).copied().unwrap_or(Around {
                    at: waiting.at,
                    ..Around::default()
                })
            }
            None if waiting.is_fixed && is_window => Around {
                scrolls: (false, false),
                ..own
            },
            None if is_window || is_own && !waiting.is_fixed => match waiting.area {
                Some(area) => {
                    let part = own.part(area.edges);
                    if area.is_child {
                        waiting.at = part.place(waiting.part);
                    }
                    part
                }
                None => own,
            },
            _ => {
                still.push(waiting);
                continue;
            }
        };
        let (placed, inside) = lay_out(cx, child, &waiting, &around).await;
        // They are in it, and could not be placed there: they are fixed.
        rest.extend(inside.into_iter().rev());
        fragment.children.push(placed);
    }
    still
}

/// Where the inline boxes in the lines of a box are that others can refer to: from the
/// beginning of the first part to the end of the last one, without borders.
fn inlines(cx: &Cx<'_>, fragment: &Fragment) -> HashMap<BoxId, Around> {
    let mut found: HashMap<BoxId, Around> = HashMap::new();
    let mut add = |placed: &Placed, from: Point| {
        let part = &placed.fragment;
        let Some(inline) = cx.boxes.get(part.source) else {
            return;
        };
        let is_inline = matches!(inline.content, Content::Inline) && part.text.is_none();
        if !is_inline || inline.style.boxes.position == Position::Static {
            return;
        }
        let left = from.x + placed.at.x + part.border.left;
        let top = from.y + placed.at.y + part.border.top;
        let right = left + part.size.width - part.border.across();
        let bottom = top + part.size.height - part.border.down();
        let is_rtl = inline.is_rtl();
        let first = found.entry(part.source).or_insert(Around {
            at: Point {
                x: if is_rtl { right } else { left },
                y: top,
            },
            size: Size::default(),
            is_rtl,
            scrolls: (false, false),
        });
        // Until all are found, the corner is where it begins, on the right perhaps.
        let end = if is_rtl { left } else { right };
        first.size = Size {
            width: end - first.at.x,
            height: bottom - first.at.y,
        };
    };
    cx.charge(fragment.children.len());
    for placed in &fragment.children {
        add(placed, Point::default());
        let is_anonymous = |b: &LayoutBox| b.node.is_none() && !b.is_page;
        if cx
            .boxes
            .get(placed.fragment.source)
            .is_some_and(is_anonymous)
            && placed.fragment.text.is_none()
        {
            cx.charge(placed.fragment.children.len());
            for inner in &placed.fragment.children {
                add(inner, placed.at);
            }
        }
    }
    for around in found.values_mut() {
        if around.is_rtl {
            around.at.x += around.size.width;
            around.size.width = -around.size.width;
        }
        around.size.width = around.size.width.or_zero();
        around.size.height = around.size.height.or_zero();
    }
    found
}

/// One direction of a box: its place from the beginning of what it refers to.
struct Line {
    start: Option<Length>,
    end: Option<Length>,
    /// Where its middle is instead.
    middle: Option<Length>,
    /// The size of what it refers to.
    all: Length,
}

impl Line {
    fn new(start: &AutoLength, end: &AutoLength, all: Length) -> Self {
        let read = |inset: &AutoLength| match inset {
            AutoLength::Auto => None,
            AutoLength::Length(length) => Some(Length::of(length, all)),
        };
        Self {
            start: read(start),
            end: read(end),
            middle: None,
            all,
        }
    }

    fn is_open(&self) -> bool {
        self.start.is_none() || self.end.is_none()
    }

    /// If there are no insets, takes those that keep a part of the box at some place.
    fn stay(&mut self, at: Length, part: Anchor) {
        if self.start.is_none() && self.end.is_none() {
            match part {
                Anchor::Start => self.start = Some(at),
                Anchor::Center => self.middle = Some(at),
                Anchor::End => self.end = Some(self.all - at),
            }
        }
    }

    /// CSS Positioned Layout 3 §3.5.2: if there is less than no room between them, the one
    /// where text ends gives way.
    fn give_way(&mut self, ends_at_start: bool) {
        if let (Some(start), Some(end)) = (&mut self.start, &mut self.end)
            && *start + *end > self.all
        {
            if ends_at_start {
                *start = self.all - *end;
            } else {
                *end = self.all - *start;
            }
        }
    }

    /// The room between them.
    fn room(&self) -> Length {
        if let Some(middle) = self.middle {
            let half = middle.min(self.all - middle);
            return (half + half).or_zero();
        }
        (self.all - self.start.unwrap_or_default() - self.end.unwrap_or_default()).or_zero()
    }

    /// CSS Box Alignment 3 §4.4.1.2: puts a part of a box, margins included, at the same
    /// part of the room between the insets. If there is too little room it goes on over
    /// them, but not out of what it refers to as long as that is large enough.
    fn align(
        &mut self,
        size: Length,
        part: Anchor,
        overflowing: Overflowing,
        (scrolls, is_backward): (bool, bool),
    ) {
        let (room, start) = (self.room(), self.start.unwrap_or_default());
        let mut at = match part {
            Anchor::Start => start,
            Anchor::Center => start + (room - size).half(),
            Anchor::End => start + room - size,
        };
        if overflowing != Overflowing::Unsafe && size > room {
            let first = start.min(Length::ZERO);
            let last = (start + room).max(self.all) - size;
            at = match (scrolls, is_backward) {
                // There is no end to what can be scrolled to.
                (true, false) => at.max(first),
                (true, true) => at.min(last),
                (false, false) => at.min(last).max(first),
                (false, true) => at.max(first).min(last),
            };
        }
        self.start = Some(at);
        self.end = None;
    }
}

/// Lays one out, and gives what in it still waits, seen from where it goes.
async fn lay_out(
    cx: &Cx<'_>,
    child: &LayoutBox,
    waiting: &Waiting,
    around: &Around,
) -> (Placed, Vec<Waiting>) {
    let boxes = &child.style.boxes;
    let Size { width, height } = around.size;
    let mut margin = margins(boxes, width);
    let mut across = Line::new(&boxes.left, &boxes.right, width);
    let mut down = Line::new(&boxes.top, &boxes.bottom, height);
    // Without any insets it stays where it would have been.
    let (part_across, part_down) = waiting.part;
    across.stay(waiting.at.x - around.at.x, part_across);
    down.stay(waiting.at.y - around.at.y, part_down);
    across.give_way(around.is_rtl);
    down.give_way(false);

    let (justify, align) = (child.style.flex.justify_self, child.style.flex.align_self);
    let to_across = anchor(justify.to, around.is_rtl, child.is_rtl()).filter(|_| !across.is_open());
    let to_down = anchor(align.to, false, false).filter(|_| !down.is_open());
    let stretches = |to: AlignTo, line: &Line| to == AlignTo::Stretch && !line.is_open();

    let edges = Edges::new(child, width);
    let mut room = Room {
        width: across.room() - margin.across(),
        around_width: width,
        around_height: Some(height),
        fill_height: Some(down.room() - margin.down()),
        fits: across.is_open() || to_across.is_some(),
        ..Room::default()
    };
    let is_replaced = matches!(child.content, Content::Replaced(_));
    if matches!(boxes.height, values::Size::Auto) {
        let fill = down.room() - margin.down();
        if stretches(align.to, &down) {
            room.decided_height = Some(sizes::filling_down(boxes, &room, &edges, fill));
        } else if !is_replaced && !down.is_open() && to_down.is_none() {
            room.decided_height = sizes::stretched(boxes, &room, &edges, fill);
        }
    }
    if matches!(boxes.width, values::Size::Auto) && stretches(justify.to, &across) {
        let width = sizes::filling(cx, waiting.id, child, &room, &edges).await;
        room.decided_width = Some(width);
    }
    let answer = engine::lay_out(cx, waiting.id, room).await;
    let size = answer.fragment.size;

    let is_auto = |margin: &AutoLength| *margin == AutoLength::Auto;
    if !across.is_open() {
        let rest = across.room() - size.width - margin.across();
        match (is_auto(&boxes.margin_left), is_auto(&boxes.margin_right)) {
            // One that is too wide sticks out where text ends.
            (true, true) if rest < Length::ZERO => {
                if around.is_rtl {
                    margin.left = rest;
                } else {
                    margin.right = rest;
                }
            }
            (true, true) => {
                margin.left = rest.half();
                margin.right = rest - rest.half();
            }
            (true, false) => margin.left = rest,
            (false, true) => margin.right = rest,
            (false, false) => {
                let start = if around.is_rtl {
                    Anchor::End
                } else {
                    Anchor::Start
                };
                let part = to_across.or(stretches(justify.to, &across).then_some(start));
                if let Some(part) = part {
                    let all = size.width + margin.across();
                    let ways = (around.scrolls.0, around.is_rtl);
                    across.align(all, part, justify.overflowing, ways);
                } else if around.is_rtl {
                    // One of the insets gives way.
                    across.start = None;
                }
            }
        }
    }
    if !down.is_open() {
        let rest = down.room() - size.height - margin.down();
        match (is_auto(&boxes.margin_top), is_auto(&boxes.margin_bottom)) {
            (true, true) => {
                margin.top = rest.half();
                margin.bottom = rest - rest.half();
            }
            (true, false) => margin.top = rest,
            (false, true) => margin.bottom = rest,
            (false, false) => {
                let part = to_down.or(stretches(align.to, &down).then_some(Anchor::Start));
                if let Some(part) = part {
                    let all = size.height + margin.down();
                    down.align(all, part, align.overflowing, (around.scrolls.1, false));
                }
            }
        }
    }
    let place = |line: &Line, before: Length, after: Length, size: Length| match line.start {
        Some(start) => start + before,
        None if line.middle.is_some() => {
            line.middle.unwrap_or_default() - (before + size + after).half() + before
        }
        None => line.all - line.end.unwrap_or_default() - after - size,
    };
    let at = Point {
        x: around.at.x + place(&across, margin.left, margin.right, size.width),
        y: around.at.y + place(&down, margin.top, margin.bottom, size.height),
    };
    cx.charge(answer.waiting.len());
    let inside = answer.waiting.iter();
    let inside = inside.map(|waiting| Waiting {
        at: Point {
            x: waiting.at.x + at.x,
            y: waiting.at.y + at.y,
        },
        area: None,
        ..*waiting
    });
    let placed = Placed {
        at,
        margin,
        fragment: answer.fragment,
    };
    (placed, inside.collect())
}

/// How far what is in a fragment sticks out of its padding on each side. `follows` are the
/// edges of what follows each other in it, from its corner.
fn reach(cx: &Cx<'_>, source: &LayoutBox, fragment: &Fragment, follows: Sides) -> Sides {
    let (border, size) = (fragment.border, fragment.size);
    let inner_right = size.width - border.right;
    let inner_bottom = size.height - border.bottom;
    let mut edges = Sides {
        top: border.top,
        right: inner_right,
        bottom: inner_bottom,
        left: border.left,
    };
    let mut add = |other: Sides| {
        edges.top = edges.top.min(other.top);
        edges.right = edges.right.max(other.right);
        edges.bottom = edges.bottom.max(other.bottom);
        edges.left = edges.left.min(other.left);
    };
    for child in &fragment.children {
        let inner = &child.fragment;
        let Some(of) = cx.boxes.get(inner.source) else {
            continue;
        };
        // A fixed one does not move when anything is scrolled.
        if source.parent.is_none() && of.style.boxes.position == Position::Fixed {
            continue;
        }
        let Point { x, y } = child.at;
        let mut all = Sides {
            top: y,
            right: x + inner.size.width - inner.hangs.1,
            bottom: y + inner.size.height,
            left: x + inner.hangs.0,
        };
        let edges = all;
        if inner.text.is_none() {
            let (across, down) = of.lets_out();
            if across {
                all.left += inner.border.left - inner.reach.left;
                all.right += inner.reach.right - inner.border.right;
            }
            if down {
                all.top += inner.border.top - inner.reach.top;
                all.bottom += inner.reach.bottom - inner.border.bottom;
            }
            // Its borders count even if nothing sticks out of them.
            all.left = all.left.min(edges.left);
            all.top = all.top.min(edges.top);
            all.right = all.right.max(edges.right);
            all.bottom = all.bottom.max(edges.bottom);
        }
        // CSS Overflow 3 §2.2: there is nothing to scroll to in what has no area.
        if all.left < all.right && all.top < all.bottom {
            add(all);
        }
    }
    // Where the content ends counts in each direction on its own.
    if source.scrolls() || follows.left < follows.right && follows.top < follows.bottom {
        add(follows);
    }
    Sides {
        top: border.top - edges.top,
        right: edges.right - inner_right,
        bottom: edges.bottom - inner_bottom,
        left: border.left - edges.left,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use otf_browser_style::values::LengthPercentage;

    fn px(px: f64) -> Length {
        Length::from_px(px)
    }

    fn inset(px: f64) -> AutoLength {
        AutoLength::Length(LengthPercentage::Sum {
            length: px,
            percent: None,
        })
    }

    /// One that is 20 high at 100, in a box from 50 to 250, with a view that is 100 high.
    fn down(boxes: &BoxStyle, scrolled: f64) -> f64 {
        let size = |height| Size {
            width: px(100.0),
            height: px(height),
        };
        let at = |y| Point {
            x: Length::ZERO,
            y: px(y),
        };
        let own = (at(100.0), size(20.0), Sides::default());
        let view = (at(scrolled), size(100.0));
        let moved = stick(boxes, false, own, view, (at(50.0), size(200.0)));
        assert_eq!(moved.x, Length::ZERO);
        moved.y.to_px()
    }

    #[test]
    fn sticks_to_the_top() {
        let boxes = BoxStyle {
            position: Position::Sticky,
            top: inset(10.0),
            ..BoxStyle::default()
        };
        for (scrolled, moved) in [(0.0, 0.0), (90.0, 0.0), (95.0, 5.0), (500.0, 130.0)] {
            assert_eq!(down(&boxes, scrolled), moved, "scrolled by {scrolled}");
        }
        assert_eq!(down(&BoxStyle::default(), 500.0), 0.0);
    }

    #[test]
    fn sticks_to_the_bottom() {
        let mut boxes = BoxStyle {
            position: Position::Sticky,
            bottom: inset(0.0),
            ..BoxStyle::default()
        };
        for (scrolled, moved) in [(30.0, 0.0), (0.0, -20.0), (-100.0, -50.0)] {
            assert_eq!(down(&boxes, scrolled), moved, "scrolled by {scrolled}");
        }
        // Both do not fit, so that the top wins.
        (boxes.top, boxes.bottom) = (inset(50.0), inset(50.0));
        assert_eq!(down(&boxes, 60.0), 10.0);
        assert_eq!(down(&boxes, 40.0), -10.0);
    }
}
