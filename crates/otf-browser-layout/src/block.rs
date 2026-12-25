//! Blocks below each other, and floating boxes beside them: CSS 2 §8.3.1, §9.4.1, §9.5
//! and §10.3.3.
//!
//! The margins above the first thing in a block collapse with its own, so where the
//! block begins is only known once something in it is found that keeps them apart. Until
//! then `top` is none, and all in it so far has no height. A floating box has to go
//! somewhere before that. It gets the place that the margins so far would give, and the
//! answer says so. If that was wrong, the block is asked once more, with the place given.

use otf_browser_style::BoxStyle;
use otf_browser_style::values::{AutoLength, TextAlign, TextDirection};

use crate::boxes::{Content, LayoutBox};
use crate::engine::{self, Answer, Cx, Margins, Room};
use crate::floats::{FloatBox, Floats, Gap, Side, cleared};
use crate::lines;
use crate::positioned::{self, Justify, Waiting};
use crate::sizes::{self, Edges, Height, margins};
use crate::{BoxId, Fragment, Length, Placed, Point, Sides, Size};

/// Lays out a box with blocks in it.
pub(crate) async fn lay_out(cx: &Cx<'_>, id: BoxId, room: Room) -> Answer {
    let Some(source) = cx.boxes.get(id) else {
        let fragment = Fragment::new(id, Size::default());
        return Answer {
            margins: room.margins,
            ..Answer::new(fragment, None)
        };
    };
    let mut edges = Edges::new(source, room.around_width);
    let mut shift = Length::ZERO;
    if let Some(cell) = room.cell {
        // CSS Tables 3 §3.10.2: it is moved by padding, which does not count otherwise.
        (edges.border, shift) = (cell.border, cell.shift);
        edges.padding.top += shift;
    }
    let width = sizes::width(cx, id, source, &room, &edges).await;
    let height = Height::new(&source.style.boxes, &room, &edges, width);
    let is_independent = source.is_independent();
    let inner = Inner {
        left: edges.left(),
        width: (width - edges.across()).or_zero(),
        // The parts of a page that the layout itself needed do not count.
        height: match source.node {
            None if !source.is_page => room.around_height,
            _ if room.is_open => None,
            _ => height
                .definite
                .map(|height| (height - edges.down() + shift).or_zero()),
        },
        awaits_height: match room.cell {
            Some(cell) => room.ignores_height && cell.has_height,
            None => source.node.is_none() && room.awaits_height,
        },
        keeps_margins: (
            is_independent || edges.top() > Length::ZERO,
            is_independent || edges.bottom() > Length::ZERO,
        ),
        direction: source.style.direction.direction,
    };

    let x = if is_independent {
        Length::ZERO
    } else {
        let margin = margins(&source.style.boxes, room.around_width);
        let right = room.around_width - margin.right;
        across(
            &source.style.boxes,
            margin,
            (margin.left, right),
            width,
            room.is_rtl,
            room.justify,
        )
        .0
    };
    let mut flow = Flow {
        top: None,
        place: room.place,
        adjoins: room.adjoins,
        end: edges.top(),
        margins: room.margins,
        keeps_margins: false,
        x: x + edges.left(),
        floats: room.floats.clone(),
        added: Vec::new(),
        looked_from: None,
        baselines: None,
        has_only_tables: false,
        follows: Sides {
            top: edges.top(),
            right: edges.left(),
            bottom: edges.top(),
            left: edges.left() + inner.width,
        },
        waiting: Vec::new(),
        children: Vec::new(),
    };
    if is_independent || edges.top() > Length::ZERO {
        flow.begin();
    }
    if let Some(lines) = lines::of(source) {
        lines::add(cx, source, lines, &inner, &mut flow).await;
    }
    if let Content::Blocks(blocks) = &source.content {
        for &block in blocks {
            if let Some(child) = cx.boxes.get(block) {
                let side = Side::new(child.style.boxes.float, inner.direction);
                match side.filter(|_| child.is_apart()) {
                    Some(_) if !child.is_positioned() => {
                        flow.add_float(cx, block, &inner).await;
                    }
                    _ if child.is_apart() => flow.wait(cx, block, child, source, &inner),
                    _ if child.is_independent() => {
                        flow.add_independent(cx, block, child, &inner).await;
                    }
                    _ => flow.add_block(cx, block, child, &inner).await,
                }
            }
        }
    }

    // What comes after the last margin decides whether it stays in the box.
    if is_independent || edges.bottom() > Length::ZERO || flow.keeps_margins {
        flow.begin();
        flow.end += std::mem::take(&mut flow.margins).length();
        flow.end = flow.end.max(edges.top());
    }
    let end = flow.end;
    // Only an independent box holds the floating ones in it.
    if is_independent && let Some(end) = flow.floats.end((true, true)) {
        flow.end = flow.end.max(end);
    }
    let content = (flow.end + edges.bottom()).max(edges.down());
    let is_decided = room.decided_height.is_some();
    let height_with_borders = height.with(content, is_decided).max(edges.down());
    if height_with_borders > Length::ZERO {
        flow.begin();
    }
    // The last margin reaches out of the box only if that ends where its content does.
    if flow.top.is_some() && (height.definite.is_some() || height_with_borders != content) {
        flow.margins = Margins::default();
    }
    let size = Size {
        width,
        height: height_with_borders,
    };
    let mut fragment = Fragment::new(id, size);
    fragment.border = edges.border;
    fragment.padding = edges.padding;
    fragment.baselines = seen(source, flow.baselines, size.height);
    fragment.has_only_tables = flow.has_only_tables;
    fragment.children = flow.children;
    let waiting = positioned::complete(
        cx,
        source,
        (&edges, &inner),
        &mut fragment,
        flow.waiting,
        (flow.follows, end),
    )
    .await;
    let floats = if is_independent {
        Vec::new()
    } else {
        flow.added
    };
    Answer {
        margins: flow.margins,
        floats: floats.into(),
        place: flow.place,
        adjoins: flow.adjoins,
        looked_from: flow.looked_from,
        waiting: waiting.into(),
        content,
        ..Answer::new(fragment, flow.top)
    }
}

/// CSS Box Alignment 3 §9.1: the baselines of a box that can be scrolled are not beyond its
/// edges.
pub(crate) fn seen(
    source: &LayoutBox,
    baselines: Option<(Length, Length)>,
    height: Length,
) -> Option<(Length, Length)> {
    let is_free = !sizes::scrolls(source.style.boxes.overflow_y);
    let clamp = |line: Length| {
        if is_free {
            line
        } else {
            line.within(Length::ZERO, height)
        }
    };
    baselines.map(|(first, last)| (clamp(first), clamp(last)))
}

/// §10.3.3: the left edge of a box of some width between two others, and its margins.
/// What is left goes to the margins that are `auto`. Otherwise the box is where text
/// begins.
fn across(
    boxes: &BoxStyle,
    mut margin: Sides,
    (left, right): (Length, Length),
    width: Length,
    is_rtl: bool,
    justify: Option<Justify>,
) -> (Length, Sides) {
    let is_auto = |margin: &AutoLength| *margin == AutoLength::Auto;
    let has_auto = is_auto(&boxes.margin_left) || is_auto(&boxes.margin_right);
    if let Some(justify) = justify.filter(|_| !has_auto) {
        return (left + justify.left(right - left - width, is_rtl), margin);
    }
    let rest = (right - left - width).or_zero();
    match (is_auto(&boxes.margin_left), is_auto(&boxes.margin_right)) {
        (true, true) => {
            margin.left = rest.half();
            margin.right = rest - rest.half();
        }
        (true, false) => margin.left = rest,
        (false, true) => margin.right = rest,
        (false, false) => {}
    }
    let auto = |value: &AutoLength, length| if is_auto(value) { length } else { Length::ZERO };
    let x = if is_rtl {
        right - auto(&boxes.margin_right, margin.right) - width
    } else {
        left + auto(&boxes.margin_left, margin.left)
    };
    (x, margin)
}

/// The place for what is in a box.
pub(crate) struct Inner {
    pub left: Length,
    pub width: Length,
    /// If it is known before the content is laid out.
    pub height: Option<Length>,
    /// See [`Room::awaits_height`].
    pub awaits_height: bool,
    /// Whether the margins of what is in it stay in it, above and below.
    pub keeps_margins: (bool, bool),
    pub direction: TextDirection,
}

impl Inner {
    pub fn is_rtl(&self) -> bool {
        self.direction == TextDirection::Rtl
    }

    /// CSS Sizing 4 §6.1: what `stretch` is for a block with these margins. They do not
    /// count where they could collapse with those of the box itself.
    fn fill_height(&self, margin: Sides) -> Option<Length> {
        let (top, bottom) = self.keeps_margins;
        let top = if top { margin.top } else { Length::ZERO };
        let bottom = if bottom { margin.bottom } else { Length::ZERO };
        Some(self.height? - top - bottom)
    }
}

/// The blocks so far.
///
/// There are two ways to say where something is: from the corner of the box, and, for
/// floating boxes, from where the room began. The first is `base` below the second.
pub(crate) struct Flow {
    /// How far the box begins below where its room did, once that is known.
    top: Option<Length>,
    /// The same, as far as something in it already went by it.
    place: Option<Length>,
    /// The sides with floating boxes that begin where it does. Counts until it has begun.
    adjoins: (bool, bool),
    /// Where the last block ended, from the top of the box.
    pub end: Length,
    /// The margins since then, or since the room began.
    margins: Margins,
    /// Whether they do not collapse with the one below the box.
    keeps_margins: bool,
    /// Where the content begins, from the left of the room.
    pub x: Length,
    /// The floating boxes there are, seen from the room.
    floats: Floats,
    /// Those of them that are in this box.
    added: Vec<FloatBox>,
    /// From where on the floating boxes outside matter.
    looked_from: Option<Length>,
    /// Of the first and the last line in it, from the top of the box.
    pub baselines: Option<(Length, Length)>,
    pub has_only_tables: bool,
    /// The edges of the lines, from the corner of the box.
    pub follows: Sides,
    /// The boxes in it that have to be laid out by this one or one further out.
    pub waiting: Vec<Waiting>,
    pub children: Vec<Placed>,
}

impl Flow {
    /// Something keeps the margins so far apart from what follows: the box begins here.
    pub fn begin(&mut self) {
        if self.top.is_none() {
            self.top = Some(std::mem::take(&mut self.margins).length());
        }
    }

    /// The top of the box, seen from the room.
    pub fn base(&self) -> Length {
        self.place.or(self.top).unwrap_or(Length::ZERO)
    }

    /// Where the next line goes, seen from the room.
    pub fn here(&self) -> Length {
        self.base() + self.end
    }

    /// The room for a line there.
    pub fn gap(&mut self, from: Length, to: Length, inner: &Inner) -> Gap {
        self.look_from(from);
        let gap = self.floats.gap(from, to, self.x, self.x + inner.width);
        gap.or_empty(inner.is_rtl())
    }

    /// Where a top edge would be with these margins above it, seen from the room.
    fn after(&self, margins: Margins) -> Length {
        match self.top {
            Some(_) => self.base() + self.end + margins.length(),
            None => self.place.unwrap_or(margins.length()),
        }
    }

    fn look_from(&mut self, y: Length) {
        self.looked_from = Some(self.looked_from.map_or(y, |from| from.min(y)));
    }

    /// How far down a box has to be because of `clear`, if that is below `y`.
    fn clear_to(&mut self, boxes: &BoxStyle, y: Length, inner: &Inner) -> Option<Length> {
        let sides = cleared(boxes.clear, inner.direction);
        if sides == (false, false) {
            return None;
        }
        self.look_from(y);
        // One that would only move along if the margins collapsed is in the way in any case.
        let is_adjoining =
            self.top.is_none() && (sides.0 && self.adjoins.0 || sides.1 && self.adjoins.1);
        (self.floats.end(sides)).filter(|end| *end > y || is_adjoining)
    }

    /// Asks for a block that is not independent, in a room that begins at `y`.
    async fn ask(
        &mut self,
        cx: &Cx<'_>,
        id: BoxId,
        inner: &Inner,
        y: Length,
        margins: Margins,
        place: Option<Length>,
    ) -> Answer {
        let child = cx.boxes.get(id);
        let margin = child
            .map(|child| sizes::margins(&child.style.boxes, inner.width))
            .unwrap_or_default();
        let justify = child.and_then(|child| Justify::new(cx, child, inner.is_rtl()));
        let room = Room {
            width: inner.width - margin.across(),
            around_width: inner.width,
            around_height: inner.height,
            awaits_height: inner.awaits_height,
            fill_height: inner.fill_height(margin),
            is_rtl: inner.is_rtl(),
            fits: justify.is_some_and(|justify| !justify.stretches()),
            justify,
            margins,
            place,
            adjoins: if self.top.is_none() {
                self.adjoins
            } else {
                (false, false)
            },
            floats: self.floats.shifted(self.x, y),
            ..Room::default()
        };
        engine::lay_out(cx, id, room).await
    }

    /// Takes the floating boxes from an answer to a room that began at `y`.
    fn take_floats(&mut self, cx: &Cx<'_>, answer: &Answer, y: Length) {
        cx.charge(answer.floats.len());
        for float in answer.floats.iter() {
            let float = float.seen_from(self.x, y);
            self.floats.push(float);
            self.added.push(float);
        }
        if let Some(from) = answer.looked_from {
            self.look_from(from + y);
        }
    }

    async fn add_block(&mut self, cx: &Cx<'_>, id: BoxId, child: &LayoutBox, inner: &Inner) {
        let boxes = &child.style.boxes;
        let margin = margins(boxes, inner.width);
        let before = self.margins;
        let mut above = before;
        above.add(margin.top);

        // Where it begins needs not be asked if nothing in it can collapse with what is
        // above. Then its answer also counts if only that changes.
        let begins = Edges::new(child, inner.width).top() > Length::ZERO;
        let (mut room_y, mut answer);
        let mut top;
        let mut adjoins = None;
        if begins {
            room_y = self.after(above);
            top = above.length();
            if self.clear_to(boxes, room_y, inner).is_none() {
                self.margins = above;
                self.begin();
            }
            answer = self
                .ask(cx, id, inner, room_y, Margins::default(), None)
                .await;
        } else {
            let has_begun = self.top.is_some();
            room_y = if has_begun {
                self.base() + self.end
            } else {
                Length::ZERO
            };
            let place = self.place.filter(|_| !has_begun);
            answer = self.ask(cx, id, inner, room_y, above, place).await;
            top = answer.top.unwrap_or(answer.margins.length());
            if has_begun {
                if answer.place.is_some_and(|place| place != top) {
                    answer = self.ask(cx, id, inner, room_y, above, Some(top)).await;
                }
            } else {
                self.place = self.place.or(answer.place);
                if answer.top.is_none() {
                    adjoins = Some(answer.adjoins);
                }
            }
        }

        // Where its top edge is without `clear`.
        let y = if begins {
            room_y
        } else if self.top.is_some() {
            room_y + top
        } else {
            self.place.unwrap_or(top)
        };
        if let Some(clear_to) = self.clear_to(boxes, y, inner) {
            // §9.5.2: something comes between it and the margins before.
            self.margins = before;
            self.begin();
            let mut own = Margins::default();
            own.add(margin.top);
            top = own.length();
            if begins {
                room_y = clear_to;
                answer = self
                    .ask(cx, id, inner, room_y, Margins::default(), None)
                    .await;
            } else {
                room_y = clear_to - top;
                answer = self.ask(cx, id, inner, room_y, own, None).await;
                let real = answer.top.unwrap_or(answer.margins.length());
                if real != top {
                    top = real;
                    room_y = clear_to - top;
                    answer = self.ask(cx, id, inner, room_y, own, Some(top)).await;
                }
            }
            self.take_floats(cx, &answer, room_y);
            let y = clear_to - self.base();
            let has_height = begins || answer.top.is_some();
            self.end = if has_height {
                y + answer.fragment.size.height
            } else {
                y - top
            };
            self.keeps_margins = !has_height;
            self.finish(cx, child, inner, margin, y, answer);
            return;
        }

        self.adjoins = adjoins.unwrap_or(self.adjoins);
        self.take_floats(cx, &answer, room_y);
        let y = if begins {
            // The box has begun, with this or with something before.
            let y = room_y - self.base();
            self.margins = Margins::default();
            self.end = y + answer.fragment.size.height;
            self.keeps_margins = false;
            y
        } else {
            let y = match (answer.top, self.top) {
                // It is what this box begins with.
                (Some(top), None) => {
                    self.top = Some(top);
                    self.end
                }
                (_, Some(_)) => self.end + top,
                // Its margins collapse through it.
                (None, None) => self.end,
            };
            if answer.top.is_some() {
                self.end = y + answer.fragment.size.height;
                self.keeps_margins = false;
            } else if self.top.is_some() {
                // An empty one that `clear` leaves right below a floating box, too.
                let end = self.floats.end(cleared(boxes.clear, inner.direction));
                self.keeps_margins |= end == Some(room_y + top);
            }
            y
        };
        self.finish(cx, child, inner, margin, y, answer);
    }

    fn finish(
        &mut self,
        cx: &Cx<'_>,
        child: &LayoutBox,
        inner: &Inner,
        margin: Sides,
        y: Length,
        answer: Answer,
    ) {
        self.margins = answer.margins;
        self.margins.add(margin.bottom);
        let (x, margin) = across(
            &child.style.boxes,
            margin,
            (margin.left, inner.width - margin.right),
            answer.fragment.size.width,
            inner.is_rtl(),
            Justify::new(cx, child, inner.is_rtl()),
        );
        self.put(cx, child, inner, (x, y), margin, answer);
    }

    fn put(
        &mut self,
        cx: &Cx<'_>,
        child: &LayoutBox,
        inner: &Inner,
        (x, y): (Length, Length),
        margin: Sides,
        answer: Answer,
    ) {
        let mut baselines = answer.fragment.baselines;
        if !child.is_flexbox()
            && !child.is_grid()
            && !child.is_table()
            && sizes::scrolls(child.style.boxes.overflow_y)
        {
            // CSS Box Alignment 3 §9.1: the last one of a block that can be scrolled is
            // always where its margin ends.
            let end = answer.fragment.size.height + margin.bottom;
            baselines = Some((baselines.map_or(end, |(first, _)| first), end));
        }
        let is_first = self.baselines.is_none();
        if let Some((first, last)) = baselines {
            let is_table = child.is_table() || answer.fragment.has_only_tables;
            self.baselines = Some(match self.baselines {
                Some((first, before)) if is_table && !self.has_only_tables => (first, before),
                Some((first, _)) => (first, y + last),
                None => (y + first, y + last),
            });
            self.has_only_tables = is_table && (is_first || self.has_only_tables);
        }
        self.put_apart(cx, child, inner, (x, y), margin, answer);
    }

    fn put_apart(
        &mut self,
        cx: &Cx<'_>,
        child: &LayoutBox,
        inner: &Inner,
        (x, y): (Length, Length),
        margin: Sides,
        answer: Answer,
    ) {
        let moved = positioned::moved(cx, child, inner);
        let at = Point {
            x: inner.left + x + moved.x,
            y: y + moved.y,
        };
        cx.charge(answer.waiting.len());
        let waiting = answer.waiting.iter();
        self.waiting
            .extend(waiting.map(|waiting| waiting.seen_from(at, child)));
        self.children.push(Placed {
            at,
            margin,
            fragment: answer.fragment,
        });
    }

    /// Keeps an absolutely positioned box for later, with the place where it would be.
    pub fn wait(
        &mut self,
        cx: &Cx<'_>,
        id: BoxId,
        child: &LayoutBox,
        source: &LayoutBox,
        inner: &Inner,
    ) {
        // Whether the margins stay in the box is not known before it has begun.
        let y = match self.top {
            Some(_) => self.end + self.margins.length(),
            None => self.end,
        };
        let x = if child.style.was_inline {
            // In a line without anything else.
            let here = self.base() + y;
            let gap = self.gap(here, here, inner);
            let width = gap.width().or_zero();
            let indent = Length::of(&source.style.text.indent.length, inner.width);
            let is_rtl = inner.is_rtl();
            let start = if is_rtl { width - indent } else { indent };
            let side = match source.style.text.align {
                TextAlign::Left => Length::ZERO,
                TextAlign::Right => width,
                TextAlign::Center => width.half() + indent.half(),
                TextAlign::End if is_rtl => Length::ZERO,
                TextAlign::End => width,
                TextAlign::Start | TextAlign::Justify | TextAlign::MatchParent => start,
            };
            let x = gap.left - self.x + side;
            (x, x)
        } else {
            (Length::ZERO, inner.width)
        };
        self.wait_at(cx, id, child, (x, y), inner.is_rtl(), inner);
    }

    /// The same, if the place is known: from where to where it could be, its top, and
    /// whether it grows to the left if its style says nothing of that.
    pub fn wait_at(
        &mut self,
        cx: &Cx<'_>,
        id: BoxId,
        child: &LayoutBox,
        (across, y): ((Length, Length), Length),
        to_left: bool,
        inner: &Inner,
    ) {
        let moved = positioned::moved(cx, child, inner);
        let (mut at, part) =
            positioned::static_place(cx, child, (across, y), to_left, inner.is_rtl());
        at.x += inner.left + moved.x;
        at.y += moved.y;
        let waiting = Waiting::new(id, child, at, part);
        self.waiting.push(waiting);
    }

    /// Adds a block that floating boxes do not reach into, so it goes beside or below them.
    async fn add_independent(&mut self, cx: &Cx<'_>, id: BoxId, child: &LayoutBox, inner: &Inner) {
        let boxes = &child.style.boxes;
        let margin = margins(boxes, inner.width);
        let mut above = self.margins;
        above.add(margin.top);
        self.look_from(self.after(above));
        let mut y = self.after(above);
        let clear_to = self.clear_to(boxes, y, inner);
        y = clear_to.unwrap_or(y);
        let justify = Justify::new(cx, child, inner.is_rtl());
        let mut found = self.beside(cx, (id, justify), inner, margin, y).await;
        if (clear_to.is_some() || found.y > y) && self.top.is_none() {
            // It does not go where the margins would put it. So they are kept apart, and
            // its own has no effect.
            self.begin();
            y = clear_to.unwrap_or(self.after(Margins::default()));
            found = self.beside(cx, (id, justify), inner, margin, y).await;
        } else {
            self.margins = above;
            self.begin();
        }

        let y = found.y - self.base();
        self.end = y + found.answer.fragment.size.height;
        self.keeps_margins = false;
        self.margins = Margins::default();
        self.margins.add(margin.bottom);
        let width = found.answer.fragment.size.width;
        let gap = (found.left, found.right);
        let (x, mut margin) = across(boxes, margin, gap, width, inner.is_rtl(), justify);
        // Those that are `auto` reach to the edges of the block, not to a floating box.
        if boxes.margin_left == AutoLength::Auto {
            margin.left = x.or_zero();
        }
        if boxes.margin_right == AutoLength::Auto {
            margin.right = (inner.width - x - width).or_zero();
        }
        self.put(cx, child, inner, (x, y), margin, found.answer);
    }

    /// The first place from `y` on where such a block fits.
    async fn beside(
        &self,
        cx: &Cx<'_>,
        (id, justify): (BoxId, Option<Justify>),
        inner: &Inner,
        margin: Sides,
        mut y: Length,
    ) -> Found {
        let (left, right) = (self.x + margin.left, self.x + inner.width - margin.right);
        // Beside a floating box it does not stick out to the other side.
        let gap_at = |from: Length, to: Length| {
            let mut gap = self.floats.gap(from, to, left, right);
            if gap.next.is_some() {
                gap.left = gap.left.max(self.x);
                gap.right = gap.right.min(self.x + inner.width);
            }
            gap.or_empty(inner.is_rtl())
        };
        let mut gap = gap_at(y, y);
        loop {
            let room = Room {
                width: gap.width(),
                around_width: inner.width,
                around_height: inner.height,
                awaits_height: inner.awaits_height,
                fill_height: inner.fill_height(margin),
                fits: justify.is_some_and(|justify| !justify.stretches()),
                justify,
                ..Room::default()
            };
            let answer = engine::lay_out(cx, id, room).await;
            let size = answer.fragment.size;
            let over_all = gap_at(y, y + size.height);
            match over_all.next {
                Some(next) if size.width > over_all.width() => {
                    if over_all.width() < gap.width() {
                        // It may still get narrower.
                        gap = over_all;
                    } else {
                        y = next;
                        gap = gap_at(y, y);
                    }
                }
                _ => {
                    return Found {
                        y,
                        left: over_all.left - self.x,
                        right: over_all.right - self.x,
                        answer,
                    };
                }
            }
        }
    }

    /// Puts a floating box where the last block ended.
    pub async fn add_float(&mut self, cx: &Cx<'_>, id: BoxId, inner: &Inner) {
        if let Some(float) = self.ask_float(cx, id, inner).await {
            let y = self.after(self.margins);
            self.place_float(cx, float, y, inner);
        }
    }

    /// Lays a floating box out.
    pub async fn ask_float<'a>(
        &self,
        cx: &Cx<'a>,
        id: BoxId,
        inner: &Inner,
    ) -> Option<Floating<'a>> {
        let child = cx.boxes.get(id)?;
        let side = Side::new(child.style.boxes.float, inner.direction)?;
        let margin = margins(&child.style.boxes, inner.width);
        let room = Room {
            width: inner.width - margin.across(),
            around_width: inner.width,
            around_height: inner.height,
            awaits_height: inner.awaits_height,
            fits: true,
            ..Room::default()
        };
        let answer = engine::lay_out(cx, id, room).await;
        Some(Floating {
            child,
            side,
            margin,
            answer,
        })
    }

    /// Puts a floating box where there is room for it from `y` on.
    pub fn place_float(&mut self, cx: &Cx<'_>, float: Floating<'_>, y: Length, inner: &Inner) {
        let width = float.width();
        let Floating {
            child,
            side,
            margin,
            answer,
        } = float;
        let boxes = &child.style.boxes;
        let from = self.clear_to(boxes, y, inner).map_or(y, |end| end.max(y));
        if self.top.is_none() {
            self.place = Some(y);
            match side {
                Side::Left => self.adjoins.0 = true,
                Side::Right => self.adjoins.1 = true,
            }
        }
        self.look_from(y);
        let (x, y) = self.floats.place(
            side,
            width,
            from,
            (self.x, self.x + inner.width),
            inner.is_rtl(),
        );
        let height = answer.fragment.size.height + margin.down();
        let float = FloatBox {
            side,
            left: x,
            right: x + width,
            top: y,
            bottom: y + height.or_zero(),
        };
        self.floats.push(float);
        self.added.push(float);
        let y = y + margin.top - self.base();
        let x = x - self.x + margin.left;
        self.put_apart(cx, child, inner, (x, y), margin, answer);
    }
}

/// A floating box that has no place yet.
pub(crate) struct Floating<'a> {
    child: &'a LayoutBox,
    side: Side,
    margin: Sides,
    answer: Answer,
}

impl Floating<'_> {
    /// Its width with margins.
    pub fn width(&self) -> Length {
        self.answer.fragment.size.width + self.margin.across()
    }
}

/// A place beside floating boxes.
struct Found {
    /// Seen from the room.
    y: Length,
    /// The room that there is, from the left of the content.
    left: Length,
    right: Length,
    answer: Answer,
}
