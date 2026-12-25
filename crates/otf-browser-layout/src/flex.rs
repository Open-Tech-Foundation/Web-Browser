//! Flexboxes: CSS Flexible Box Layout 1 §9.
//!
//! Sizes and places are along the *main* axis, in which the items follow each other, and
//! the *cross* axis. They are counted from where the first item or line goes, and only
//! turned into left and top at the end. All sizes are with borders.
//!
//! An item is asked for its height up to three times: for that of its content, for that
//! at the width it gets, and once more if it is stretched. Those answers are kept, so
//! flexboxes inside each other do not multiply that.

use otf_browser_style::values::{
    AlignTo, Alignment, AutoLength, FlexDirection, FlexWrap, Gap, Overflowing, Size as Wanted,
};
use otf_browser_style::{BoxStyle, FlexStyle};

use crate::block::{Inner, seen};
use crate::boxes::{Content, LayoutBox};
use crate::engine::{self, Answer, Cx, Room, Widths};
use crate::positioned::{self, Anchor, Waiting};
use crate::sizes::{self, Edges, Height, Ratio, margins};
use crate::{BoxId, Fragment, Length, Placed, Point, Sides, Size, replaced};

/// Which way the items and lines go.
#[derive(Clone, Copy, Debug)]
struct Axes {
    /// Whether the items are beside each other.
    is_row: bool,
    /// Whether they go the other way than text and blocks do.
    is_reverse: bool,
    /// Whether the first item is on the right or at the bottom.
    main_flips: bool,
    /// Whether there can be several lines.
    wraps: bool,
    /// Whether the lines go the other way.
    is_wrap_reverse: bool,
    /// Whether the first line is on the right or at the bottom.
    cross_flips: bool,
}

impl Axes {
    /// Whether what is in it begins on the right, and at the bottom.
    fn begins(self) -> (bool, bool) {
        if self.is_row {
            (self.main_flips, self.cross_flips)
        } else {
            (self.cross_flips, self.main_flips)
        }
    }

    fn new(source: &LayoutBox) -> Self {
        let style = &source.style.flex;
        let is_rtl = source.is_rtl();
        let (is_row, is_reverse) = match style.direction {
            FlexDirection::Row => (true, false),
            FlexDirection::RowReverse => (true, true),
            FlexDirection::Column => (false, false),
            FlexDirection::ColumnReverse => (false, true),
        };
        let is_wrap_reverse = style.wrap == FlexWrap::Reverse;
        Self {
            is_row,
            is_reverse,
            main_flips: is_reverse != (is_row && is_rtl),
            wraps: style.wrap != FlexWrap::None,
            is_wrap_reverse,
            cross_flips: is_wrap_reverse != (!is_row && is_rtl),
        }
    }

    /// Whether what sticks out in the main direction can be scrolled to.
    fn scrolls(self, boxes: &BoxStyle) -> bool {
        sizes::scrolls(if self.is_row {
            boxes.overflow_x
        } else {
            boxes.overflow_y
        })
    }

    fn cross(self, size: Size) -> Length {
        if self.is_row { size.height } else { size.width }
    }

    /// What margins take in the main direction.
    fn main_of(self, sides: Sides) -> Length {
        if self.is_row {
            sides.across()
        } else {
            sides.down()
        }
    }

    fn cross_of(self, sides: Sides) -> Length {
        if self.is_row {
            sides.down()
        } else {
            sides.across()
        }
    }
}

/// Whether what is in a flexbox begins on the right, and at the bottom.
pub(crate) fn begins(source: &LayoutBox) -> (bool, bool) {
    Axes::new(source).begins()
}

/// Where something is in the room there is, seen from the first item or line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    First,
    Center,
    Last,
    Between,
    Around,
    Evenly,
    Stretch,
    /// By the first or last line of text.
    Baseline,
    LastBaseline,
}

impl Place {
    /// `is_reverse` tells whether the first one is where text would end.
    pub fn new(to: AlignTo, is_reverse: bool) -> Self {
        let (start, end) = if is_reverse {
            (Self::Last, Self::First)
        } else {
            (Self::First, Self::Last)
        };
        match to {
            AlignTo::FlowStart => Self::First,
            AlignTo::FlowEnd => Self::Last,
            AlignTo::End | AlignTo::SelfEnd | AlignTo::Right => end,
            AlignTo::Start | AlignTo::SelfStart | AlignTo::Left => start,
            AlignTo::Center => Self::Center,
            AlignTo::SpaceBetween => Self::Between,
            AlignTo::SpaceAround => Self::Around,
            AlignTo::SpaceEvenly => Self::Evenly,
            AlignTo::Baseline => Self::Baseline,
            AlignTo::LastBaseline => Self::LastBaseline,
            AlignTo::Auto | AlignTo::Normal | AlignTo::Stretch => Self::Stretch,
        }
    }

    /// Where the first of some things goes that leave `rest` free, and what comes between
    /// two of them.
    ///
    /// `start` is where they go if they are not to stick out where text begins.
    pub fn spread(self, rest: Length, count: usize, start: Start) -> (Length, Length) {
        let is_over = rest < Length::ZERO;
        let place = match self {
            Self::Between if is_over || count < 2 => Self::First,
            Self::Around | Self::Evenly if is_over => start.place,
            _ if is_over && start.is_safe => start.place,
            _ => self,
        };
        let count = f64::from(u32::try_from(count).unwrap_or(u32::MAX));
        let part = |of: f64| Length::from_px(rest.to_px() / of);
        match place {
            Self::Center => (rest.half(), Length::ZERO),
            Self::Last | Self::LastBaseline => (rest, Length::ZERO),
            Self::Between => (Length::ZERO, part(count - 1.0)),
            Self::Around => (part(count * 2.0), part(count)),
            Self::Evenly => (part(count + 1.0), part(count + 1.0)),
            Self::First | Self::Stretch | Self::Baseline => (Length::ZERO, Length::ZERO),
        }
    }
}

/// Where text begins, and whether something that is too large has to go there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Start {
    place: Place,
    is_safe: bool,
}

impl Start {
    pub fn new(overflowing: Overflowing, is_reverse: bool) -> Self {
        Self {
            place: Place::new(AlignTo::Start, is_reverse),
            is_safe: overflowing == Overflowing::Safe,
        }
    }
}

/// `justify-content`. Where text begins and ends only matters in a row.
fn justify(source: &LayoutBox, axes: Axes) -> (Place, Start) {
    let Alignment { to, overflowing } = source.style.flex.justify_content;
    let is_reverse = match to {
        // These are real sides.
        AlignTo::Left | AlignTo::Right if axes.is_row => axes.main_flips,
        _ => axes.is_reverse,
    };
    let to = match to {
        AlignTo::Right if !axes.is_row => AlignTo::Start,
        to => to,
    };
    (
        Place::new(to, is_reverse),
        Start::new(overflowing, axes.is_reverse),
    )
}

/// `align-self` of an item, or `align-items` of the box around it.
fn align(source: &LayoutBox, child: &LayoutBox, axes: Axes) -> (Place, Start) {
    let own = child.style.flex.align_self;
    let Alignment { to, overflowing } = if own.to == AlignTo::Auto {
        source.style.flex.align_items
    } else {
        own
    };
    let is_self = matches!(to, AlignTo::SelfStart | AlignTo::SelfEnd);
    let is_other_way = is_self && !axes.is_row && child.is_rtl() != source.is_rtl();
    let place = Place::new(to, axes.is_wrap_reverse != is_other_way);
    (place, Start::new(overflowing, axes.is_wrap_reverse))
}

/// The gaps between items and between lines.
fn gaps(style: &FlexStyle, axes: Axes, width: Length, height: Option<Length>) -> (Length, Length) {
    let read = |gap: &Gap, all: Length| match gap {
        Gap::Normal => Length::ZERO,
        Gap::Length(length) => Length::of(length, all).or_zero(),
    };
    let across = read(&style.column_gap, width);
    let down = read(&style.row_gap, height.unwrap_or_default());
    if axes.is_row {
        (across, down)
    } else {
        (down, across)
    }
}

pub(crate) fn is_auto(margin: &AutoLength) -> bool {
    *margin == AutoLength::Auto
}

/// The items in the order in which they are laid out, and what is positioned.
pub(crate) fn items_of<'a>(cx: &Cx<'a>, source: &'a LayoutBox) -> (Vec<Child<'a>>, Vec<Child<'a>>) {
    let blocks: &[BoxId] = match &source.content {
        Content::Blocks(blocks) => blocks,
        _ => &[],
    };
    let children = blocks
        .iter()
        .filter_map(|&id| Some((id, cx.boxes.get(id)?)));
    let (positioned, mut items): (Vec<_>, Vec<_>) =
        children.partition(|(_, child)| child.is_positioned());
    cx.charge(blocks.len());
    items.sort_by_key(|(_, child)| child.style.flex.order);
    (items, positioned)
}

pub(crate) type Child<'a> = (BoxId, &'a LayoutBox);

/// Something that is laid out in the flexbox.
struct Item<'a> {
    id: BoxId,
    source: &'a LayoutBox,
    /// Those that are `auto` get what is left at the end.
    margin: Sides,
    place: Place,
    start: Start,
    /// Whether it is as large as its line in the cross direction.
    stretches: bool,
    /// Whether it is that, or something in its style is: `stretch` stands for that size.
    fills: bool,
    /// Its width, if that is known without laying it out.
    decided_width: Option<Length>,
    /// The size to start from.
    base: Length,
    least: Length,
    most: Length,
    /// Its size in the main direction.
    main: Length,
    /// Whether percentages of the height can be used in it, if that is the main direction.
    has_height: bool,
    /// What its padding and borders take in that direction.
    edges: Length,
    /// How far its size was off its limits.
    off: Length,
    answer: Option<Answer>,
}

impl Item<'_> {
    fn hypothetical(&self) -> Length {
        self.base.within(self.least, self.most)
    }

    fn size(&self) -> Size {
        let fragment = self.answer.as_ref().map(|answer| answer.fragment.size);
        fragment.unwrap_or(Size {
            width: self.decided_width.unwrap_or_default(),
            height: self.main,
        })
    }

    /// Whether one of its margins in the cross direction is `auto`.
    fn has_auto_cross(&self, axes: Axes) -> bool {
        let boxes = &self.source.style.boxes;
        if axes.is_row {
            is_auto(&boxes.margin_top) || is_auto(&boxes.margin_bottom)
        } else {
            is_auto(&boxes.margin_left) || is_auto(&boxes.margin_right)
        }
    }

    /// How far its outer edge towards the first line is from its first or last baseline.
    /// One without text stands on its lower edge. In a column nothing stands on lines of
    /// text that are across, and the left edge takes their place.
    fn baseline(&self, axes: Axes, is_last: bool) -> Length {
        if !axes.is_row {
            return if axes.cross_flips {
                self.size().width + self.margin.right
            } else {
                self.margin.left
            };
        }
        let height = self.size().height;
        let baselines = self.answer.as_ref().and_then(|a| a.fragment.baselines);
        let baseline = baselines.map_or(height, |(first, last)| if is_last { last } else { first });
        if axes.cross_flips {
            height - baseline + self.margin.bottom
        } else {
            baseline + self.margin.top
        }
    }
}

/// What all items have in common.
struct Setting<'a> {
    source: &'a LayoutBox,
    axes: Axes,
    /// The size of the content. The height is what percentages can be of.
    width: Length,
    height: Option<Length>,
    /// The height of the only line of a row, if it is already known.
    line_height: Option<Length>,
}

impl Setting<'_> {
    /// The room for an item that has these margins.
    fn room(&self, margin: Sides) -> Room {
        Room {
            width: self.width - margin.across(),
            around_width: self.width,
            around_height: self.height,
            fits: true,
            ..Room::default()
        }
    }

    /// Works out the size that an item starts from, and its limits: §9.2 and §4.5.
    /// `decided_width` is only for a column.
    async fn item<'a>(
        &self,
        cx: &Cx<'a>,
        (id, child): Child<'a>,
        decided_width: Option<Length>,
    ) -> Item<'a> {
        let axes = self.axes;
        let boxes = &child.style.boxes;
        let edges = Edges::new(child, self.width);
        let margin = margins(boxes, self.width);
        let (place, start) = align(self.source, child, axes);
        let cross_sizes = if axes.is_row {
            [&boxes.height, &boxes.min_height, &boxes.max_height]
        } else {
            [&boxes.width, &boxes.min_width, &boxes.max_width]
        };
        let flex = &child.style.flex;
        let mut item = Item {
            id,
            source: child,
            margin,
            place,
            start,
            stretches: false,
            fills: false,
            decided_width,
            base: Length::ZERO,
            least: Length::ZERO,
            most: Length::MAX,
            main: Length::ZERO,
            has_height: true,
            edges: Length::ZERO,
            off: Length::ZERO,
            answer: None,
        };
        item.stretches = place == Place::Stretch
            && *cross_sizes[0] == Wanted::Auto
            && !item.has_auto_cross(axes);
        item.fills = item.stretches || cross_sizes.contains(&&Wanted::Stretch);
        let basis = match &flex.basis {
            Wanted::Auto if axes.is_row => &boxes.width,
            Wanted::Auto => &boxes.height,
            basis => basis,
        };
        let sizes = if axes.is_row {
            self.widths(cx, &item, basis, &edges).await
        } else {
            self.heights(cx, &item, basis, &edges).await
        };
        item.has_height = axes.is_row || self.height.is_some() || sizes.is_definite;
        item.base = sizes.base;
        let edges = if axes.is_row {
            edges.across()
        } else {
            edges.down()
        };
        item.edges = edges;
        item.most = sizes.most.unwrap_or(Length::MAX).max(edges);
        item.least = match sizes.least {
            Some(least) => least,
            // A percentage of a height that is not known is no limit.
            None if axes.scrolls(boxes) || !sizes.is_automatic => edges,
            None => {
                let is_replaced = matches!(child.content, Content::Replaced(_));
                let content = match sizes.from_ratio {
                    Some(other) if is_replaced => sizes.content.min(other),
                    Some(other) => sizes.content.max(other),
                    None => sizes.content,
                };
                let wanted = sizes.wanted.unwrap_or(Length::MAX);
                content.min(wanted).min(item.most)
            }
        };
        item.least = item.least.max(edges);
        item
    }

    /// The sizes of an item in a row.
    async fn widths(
        &self,
        cx: &Cx<'_>,
        item: &Item<'_>,
        basis: &Wanted,
        edges: &Edges,
    ) -> MainSizes {
        let boxes = &item.source.style.boxes;
        let mut room = self.room(item.margin);
        if item.stretches
            && let Some(line) = self.line_height
        {
            let fill = line - item.margin.down();
            room.decided_height = Some(sizes::filling_down(boxes, &room, edges, fill));
        }
        let height = sizes::definite_height(boxes, &room, edges);
        let (ratio, content, least);
        if let Content::Replaced(natural) = item.source.content {
            let size = replaced::free_size(item.source, natural, &room, edges, true);
            ratio = replaced::ratio_of(item.source, natural);
            least = size.width;
            content = Widths { least, most: least };
        } else {
            let height = sizes::height_inside(item.source, &room, edges);
            let inside = engine::widths_within(cx, item.id, height, room.around_width).await;
            ratio = Ratio::new(boxes);
            content = sizes::with_ratio(inside, boxes, &room, edges);
            let (from, to) = sizes::limits_from_height(boxes, &room, edges);
            least = (inside.least + edges.across()).within(from, to);
        }
        let read = |size: &Wanted| sizes::width_of(size, content, boxes, &room, edges);
        MainSizes {
            base: read(basis).unwrap_or(content.most),
            is_definite: true,
            content: least,
            wanted: match &boxes.width {
                Wanted::Length(_) | Wanted::Stretch => read(&boxes.width),
                _ => None,
            },
            from_ratio: ratio
                .zip(height)
                .map(|(ratio, height)| ratio.width(height, edges)),
            is_automatic: true,
            least: read(&boxes.min_width),
            most: read(&boxes.max_width),
        }
    }

    /// The same in a column.
    async fn heights(
        &self,
        cx: &Cx<'_>,
        item: &Item<'_>,
        basis: &Wanted,
        edges: &Edges,
    ) -> MainSizes {
        let boxes = &item.source.style.boxes;
        let mut room = self.room(item.margin);
        if item.decided_width.is_some() {
            room.decided_width = item.decided_width;
        } else if item.stretches && !self.axes.wraps {
            room.decided_width = Some(sizes::filling(cx, item.id, item.source, &room, edges).await);
        }
        let has_width = room.decided_width.is_some() || matches!(boxes.width, Wanted::Length(_));
        let (ratio, content, automatic);
        if let Content::Replaced(natural) = item.source.content {
            let size = replaced::free_size(item.source, natural, &room, edges, false);
            ratio = replaced::ratio_of(item.source, natural);
            (content, automatic) = (size.height, size.height);
        } else {
            let answer = engine::lay_out(
                cx,
                item.id,
                Room {
                    ignores_height: true,
                    ..room.clone()
                },
            )
            .await;
            ratio = Ratio::new(boxes);
            (content, automatic) = (answer.content, answer.fragment.size.height);
        }
        let known = |size: &Wanted| sizes::height_of(size, boxes, &room, edges);
        let read = |size: &Wanted| {
            known(size).or_else(|| sizes::depends_on_content(size).then_some(automatic))
        };
        MainSizes {
            base: read(basis).unwrap_or(automatic),
            is_definite: known(basis).is_some(),
            content,
            wanted: known(&boxes.height),
            from_ratio: ratio.filter(|_| has_width).map(|_| automatic),
            is_automatic: boxes.min_height == Wanted::Auto,
            least: read(&boxes.min_height),
            most: read(&boxes.max_height),
        }
    }

    /// Lays an item out, now that its size in the main direction is known, and perhaps the
    /// size that it is stretched to.
    async fn lay_out(&self, cx: &Cx<'_>, item: &Item<'_>, line: Option<Length>) -> Answer {
        let boxes = &item.source.style.boxes;
        let edges = Edges::new(item.source, self.width);
        let mut room = self.room(item.margin);
        let line = line.filter(|_| item.fills);
        if self.axes.is_row {
            room.width = item.main;
            room.decided_width = Some(item.main);
            if let Some(line) = line {
                let fill = line - item.margin.down();
                room.fill_height = Some(fill);
                if item.stretches {
                    room.decided_height = Some(sizes::filling_down(boxes, &room, &edges, fill));
                }
            }
        } else {
            room.decided_height = Some(item.main);
            room.is_open = !item.has_height;
            if let Some(line) = line {
                room.width = line - item.margin.across();
                if item.stretches {
                    let width = sizes::filling(cx, item.id, item.source, &room, &edges).await;
                    room.decided_width = Some(width);
                }
            }
        }
        engine::lay_out(cx, item.id, room).await
    }
}

/// What there is to know of the size of an item in the main direction.
struct MainSizes {
    /// Where it starts from, without its limits.
    base: Length,
    /// Whether that does not depend on what is in it.
    is_definite: bool,
    /// The least that what is in it needs.
    content: Length,
    /// What its style says that it should be.
    wanted: Option<Length>,
    /// What follows from the other size.
    from_ratio: Option<Length>,
    /// Whether the content gives the lower limit.
    is_automatic: bool,
    /// The limits, unless they are automatic.
    least: Option<Length>,
    most: Option<Length>,
}

/// §9.7: gives the free room in a line to its items, or takes from them what is missing.
async fn share_out(cx: &Cx<'_>, items: &mut [Item<'_>], axes: Axes, room: Length) {
    let outer = |item: &Item<'_>, size: Length| size + axes.main_of(item.margin);
    let hypothetical = |all, item: &Item<'_>| all + outer(item, item.hypothetical());
    let grows = items.iter().fold(Length::ZERO, hypothetical) < room;
    // The items whose size is still open, how much each counts, and what is left.
    let mut open: Vec<Open> = Vec::new();
    let mut free = room;
    for (at, item) in items.iter_mut().enumerate() {
        let flex = &item.source.style.flex;
        let size = item.hypothetical();
        let (factor, is_fixed) = if grows {
            (flex.grow.0, item.base > size)
        } else {
            (flex.shrink.0, item.base < size)
        };
        item.main = size;
        if factor == 0.0 || is_fixed {
            free -= outer(item, size);
        } else {
            free -= outer(item, item.base);
            // To shrink, a large item gives more than a small one.
            let weight = if grows {
                factor
            } else {
                factor * (item.base - item.edges).or_zero().to_px()
            };
            open.push(Open { at, factor, weight });
        }
    }
    let first_free = free;
    while !open.is_empty() {
        cx.charge(open.len().saturating_mul(4));
        cx.go_on().await;
        let factors: f64 = open.iter().map(|open| open.factor).sum();
        let mut rest = free;
        if factors < 1.0 {
            // They only take a part of it.
            let part = Length::from_px(first_free.to_px() * factors);
            if part.max(-part) < rest.max(-rest) {
                rest = part;
            }
        }
        if (rest > Length::ZERO) != grows {
            rest = Length::ZERO;
        }
        let weights: f64 = open.iter().map(|open| open.weight).sum();
        // What was given so far is rounded, not each part, so that it adds up.
        let (mut before, mut given) = (0.0, Length::ZERO);
        let mut off = 0.0;
        for Open { at, weight, .. } in &open {
            let Some(item) = items.get_mut(*at) else {
                continue;
            };
            let mut size = item.base;
            if weights > 0.0 {
                before += weight;
                let now = Length::from_px(rest.to_px() * (before / weights));
                size += now - given;
                given = now;
            }
            item.main = size.within(item.least, item.most);
            item.off = item.main - size;
            off += item.off.to_px();
        }
        open.retain(|Open { at, .. }| {
            let Some(item) = items.get(*at) else {
                return false;
            };
            let is_open =
                off > 0.0 && item.off <= Length::ZERO || off < 0.0 && item.off >= Length::ZERO;
            if !is_open {
                free -= item.main - item.base;
            }
            is_open
        });
    }
}

/// An item whose size is not decided yet.
struct Open {
    at: usize,
    factor: f64,
    weight: f64,
}

/// Items that follow each other.
#[derive(Default)]
struct Line {
    /// The first of them, and the one after the last.
    items: std::ops::Range<usize>,
    /// Its size in the cross direction.
    size: Length,
    /// How far the shared baselines are from its outer edges.
    first: Option<Length>,
    last: Option<Length>,
}

/// Lays out a flexbox.
pub(crate) async fn lay_out(cx: &Cx<'_>, id: BoxId, room: Room) -> Answer {
    let Some(source) = cx.boxes.get(id) else {
        return Answer::new(Fragment::new(id, Size::default()), None);
    };
    let axes = Axes::new(source);
    let edges = Edges::new(source, room.around_width);
    let width = sizes::width(cx, id, source, &room, &edges).await;
    let height = Height::new(&source.style.boxes, &room, &edges, width);
    let is_decided = room.decided_height.is_some();
    // The height of the content, given what is in it.
    let height_for = |content: Length| {
        let with_edges = content + edges.down();
        (height.with(with_edges, is_decided) - edges.down()).or_zero()
    };
    let known = height
        .definite
        .map(|height| (height - edges.down()).or_zero());
    let inner = Inner {
        awaits_height: false,
        left: edges.left(),
        width: (width - edges.across()).or_zero(),
        height: known.filter(|_| !room.is_open),
        keeps_margins: (true, true),
        direction: source.style.direction.direction,
    };
    let (gap, line_gap) = gaps(&source.style.flex, axes, inner.width, inner.height);
    let setting = Setting {
        source,
        axes,
        width: inner.width,
        height: inner.height,
        line_height: inner
            .height
            .filter(|_| axes.is_row && !axes.wraps && !height.needs_content()),
    };

    let (children, positioned) = items_of(cx, source);
    let mut items = Vec::with_capacity(children.len());
    for child in children {
        items.push(setting.item(cx, child, None).await);
    }
    let breaks_at = match (axes.wraps, axes.is_row) {
        (false, _) => Length::MAX,
        (true, true) => inner.width,
        (true, false) => (height.for_lines() - edges.down()).or_zero(),
    };
    let mut lines = lines_of(&items, axes, breaks_at, gap);
    let longest = lines.iter().map(|line| {
        let items = items.get(line.items.clone()).unwrap_or_default();
        let add = |all, item: &Item<'_>| all + item.hypothetical() + axes.main_of(item.margin);
        items.iter().fold(between(items.len(), gap), add)
    });
    let longest = longest.max().unwrap_or_default();
    let main = if axes.is_row {
        inner.width
    } else {
        height_for(longest)
    };

    for line in &mut lines {
        let Some(items) = items.get_mut(line.items.clone()) else {
            continue;
        };
        share_out(cx, items, axes, main - between(items.len(), gap)).await;
        let only = if axes.wraps {
            None
        } else if axes.is_row {
            setting.line_height
        } else {
            Some(inner.width)
        };
        for item in &mut *items {
            item.answer = Some(setting.lay_out(cx, item, only).await);
        }
        measure(line, items, axes);
        if !axes.wraps {
            line.size = if axes.is_row {
                height_for(line.size)
            } else {
                inner.width
            };
        }
    }

    // §9.4, §9.6: how high or wide the lines are, and where they go.
    let taken = |lines: &[Line]| {
        let add = |all, line: &Line| all + line.size;
        lines.iter().fold(between(lines.len(), line_gap), add)
    };
    let cross = if axes.is_row {
        height_for(taken(&lines))
    } else {
        inner.width
    };
    let Alignment { to, overflowing } = source.style.flex.align_content;
    let content_place = Place::new(to, axes.is_wrap_reverse);
    if axes.wraps && content_place == Place::Stretch {
        let rest = (cross - taken(&lines)).or_zero().to_px();
        let count = f64::from(u32::try_from(lines.len()).unwrap_or(u32::MAX));
        let (mut before, mut given) = (0.0, Length::ZERO);
        for line in &mut lines {
            before += 1.0;
            let now = Length::from_px(rest * (before / count));
            line.size += now - given;
            given = now;
        }
    }
    let start = Start::new(overflowing, axes.is_wrap_reverse);
    let (mut cross_at, between_lines) = if axes.wraps {
        content_place.spread(cross - taken(&lines), lines.len(), start)
    } else {
        (Length::ZERO, Length::ZERO)
    };

    let mut fragment = Fragment::new(
        id,
        Size {
            width,
            height: Length::ZERO,
        },
    );
    let mut waiting = Vec::new();
    let mut end = edges.top();
    let (justify_place, justify_start) = justify(source, axes);
    // The first and last one of each line, and then of each item in one.
    let mut baselines: Vec<(Length, Length)> = Vec::with_capacity(lines.len());
    for line in &lines {
        let Some(items) = items.get_mut(line.items.clone()) else {
            continue;
        };
        // Those that are as large as their line may only know that size now.
        if axes.wraps || axes.is_row && setting.line_height.is_none() {
            for item in items.iter_mut().filter(|item| item.fills) {
                item.answer = Some(setting.lay_out(cx, item, Some(line.size)).await);
            }
        }
        let outer = |item: &Item<'_>| item.main + axes.main_of(item.margin);
        let taken = items
            .iter()
            .fold(between(items.len(), gap), |all, item| all + outer(item));
        let is_free = give_to_margins(items, axes, main - taken);
        let (mut main_at, between_items) = if is_free {
            justify_place.spread(main - taken, items.len(), justify_start)
        } else {
            (Length::ZERO, Length::ZERO)
        };
        let mut own_baselines = Vec::with_capacity(items.len());
        let (mut shared_first, mut shared_last) = (None, None);
        for item in &mut *items {
            let size = item.size();
            let cross_in_line = place_in_line(item, axes, line);
            let outer_main = outer(item);
            let outer_cross = axes.cross(size) + axes.cross_of(item.margin);
            let turn = |flips: bool, all: Length, at: Length, size: Length| {
                if flips { all - at - size } else { at }
            };
            let along = turn(axes.main_flips, main, main_at, outer_main);
            let beside = turn(
                axes.cross_flips,
                cross,
                cross_at + cross_in_line,
                outer_cross,
            );
            let (x, y) = if axes.is_row {
                (along, beside)
            } else {
                (beside, along)
            };
            let place = Point {
                x: edges.left() + x + item.margin.left,
                y: edges.top() + y + item.margin.top,
            };
            main_at += outer_main + gap + between_items;
            end = end.max(place.y + size.height + item.margin.bottom);

            let Some(answer) = item.answer.take() else {
                continue;
            };
            let has_own = answer.fragment.baselines.is_some();
            let own = (answer.fragment.baselines).unwrap_or((size.height, size.height));
            let own = (place.y + own.0, place.y + own.1);
            // In a column only the item at the edge counts, whatever is in it.
            own_baselines.push((has_own || !axes.is_row, own));
            match item.place {
                Place::Baseline => shared_first = shared_first.or(Some(own.0)),
                Place::LastBaseline => shared_last = shared_last.or(Some(own.1)),
                _ => {}
            }
            let moved = positioned::moved(cx, item.source, &inner);
            let at = Point {
                x: place.x + moved.x,
                y: place.y + moved.y,
            };
            cx.charge(answer.waiting.len());
            let inside = answer.waiting.iter();
            waiting.extend(inside.map(|waiting| waiting.seen_from(at, item.source)));
            fragment.children.push(Placed {
                at,
                margin: item.margin,
                fragment: answer.fragment,
            });
        }
        if !axes.is_row {
            (shared_first, shared_last) = (None, None);
        }
        // §8.5: the item where text begins counts, or ends.
        if axes.is_reverse {
            own_baselines.reverse();
        }
        let mut with_own = own_baselines.iter().filter(|(has_own, _)| *has_own);
        let first = with_own.clone().next().or(own_baselines.first());
        let last = with_own.next_back().or(own_baselines.last());
        if let (Some((_, (first, _))), Some((_, (_, last)))) = (first, last) {
            baselines.push((
                shared_first.or(shared_last).unwrap_or(*first),
                shared_last.or(shared_first).unwrap_or(*last),
            ));
        }
        cross_at += line.size + line_gap + between_lines;
    }
    if axes.is_wrap_reverse {
        baselines.reverse();
    }
    let baselines = baselines.first().zip(baselines.last());
    let baselines = baselines.map(|((first, _), (_, last))| (*first, *last));

    // §4.1: the others are where they would be as the only item.
    let size = if axes.is_row {
        Size {
            width: main,
            height: cross,
        }
    } else {
        Size {
            width: cross,
            height: main,
        }
    };
    for (id, child) in positioned {
        let main_part = part_at(justify_place, axes.main_flips);
        let place = match align(source, child, axes).0 {
            // There are no other lines of text to stand on.
            Place::Baseline => Place::new(AlignTo::Start, axes.is_wrap_reverse),
            Place::LastBaseline => Place::new(AlignTo::End, axes.is_wrap_reverse),
            place => place,
        };
        let cross_part = part_at(place, axes.cross_flips);
        let (across, down) = if axes.is_row {
            (main_part, cross_part)
        } else {
            (cross_part, main_part)
        };
        let place = |part: Anchor, all: Length| match part {
            Anchor::Start => Length::ZERO,
            Anchor::Center => all.half(),
            Anchor::End => all,
        };
        let at = Point {
            x: edges.left() + place(across, size.width),
            y: edges.top() + place(down, size.height),
        };
        waiting.push(Waiting::new(id, child, at, (across, down)));
    }
    let content = if axes.is_row { taken(&lines) } else { longest };
    fragment.size.height = size.height + edges.down();
    fragment.baselines = seen(source, baselines, fragment.size.height);
    fragment.border = edges.border;
    fragment.padding = edges.padding;
    let follows = Sides {
        top: edges.top(),
        right: edges.left(),
        bottom: edges.top(),
        left: edges.left() + inner.width,
    };
    let waiting = positioned::complete(
        cx,
        source,
        (&edges, &inner),
        &mut fragment,
        waiting,
        (follows, end),
    )
    .await;
    Answer {
        waiting: waiting.into(),
        content: content + edges.down(),
        ..Answer::new(fragment, Some(room.margins.length()))
    }
}

/// What the gaps between some things take.
fn between(count: usize, gap: Length) -> Length {
    let count = u32::try_from(count.saturating_sub(1)).unwrap_or(u32::MAX);
    Length::from_px(gap.to_px() * f64::from(count))
}

/// §9.3: which items are in which line.
fn lines_of(items: &[Item<'_>], axes: Axes, room: Length, gap: Length) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let (mut start, mut taken) = (0, Length::ZERO);
    for (at, item) in items.iter().enumerate() {
        let size = item.hypothetical() + axes.main_of(item.margin);
        if at > start {
            taken += gap;
            if axes.wraps && taken + size > room {
                lines.push(Line {
                    items: start..at,
                    ..Line::default()
                });
                (start, taken) = (at, Length::ZERO);
            }
        }
        taken += size;
    }
    if start < items.len() || !axes.wraps {
        lines.push(Line {
            items: start..items.len(),
            ..Line::default()
        });
    }
    lines
}

/// §9.4: how much its items need in the cross direction, and where baselines are shared.
fn measure(line: &mut Line, items: &[Item<'_>], axes: Axes) {
    // How far each group reaches towards the first line, and away from it.
    let (mut first, mut last) = (None::<(Length, Length)>, None::<(Length, Length)>);
    let mut largest = Length::ZERO;
    for item in items {
        let outer = axes.cross(item.size()) + axes.cross_of(item.margin);
        let group = match item.place {
            _ if item.has_auto_cross(axes) => None,
            Place::Baseline => Some((&mut first, false)),
            Place::LastBaseline => Some((&mut last, true)),
            _ => None,
        };
        if let Some((group, is_last)) = group {
            let before = item.baseline(axes, is_last);
            let after = outer - before;
            let (most_before, most_after) = group.unwrap_or((before, after));
            *group = Some((most_before.max(before), most_after.max(after)));
        } else {
            largest = largest.max(outer);
        }
    }
    for (before, after) in first.into_iter().chain(last) {
        largest = largest.max(before + after);
    }
    line.size = largest;
    line.first = first.map(|(before, _)| before);
    line.last = last.map(|(_, after)| after);
}

/// §9.5: gives what is left to margins that are `auto`. Whether there are none of those,
/// so that it is left for something else.
fn give_to_margins(items: &mut [Item<'_>], axes: Axes, rest: Length) -> bool {
    let count_of = |item: &Item<'_>| {
        let boxes = &item.source.style.boxes;
        let (start, end) = if axes.is_row {
            (&boxes.margin_left, &boxes.margin_right)
        } else {
            (&boxes.margin_top, &boxes.margin_bottom)
        };
        (is_auto(start), is_auto(end))
    };
    if rest <= Length::ZERO {
        return true;
    }
    let count: u32 = items
        .iter()
        .map(count_of)
        .map(|(start, end)| u32::from(start).saturating_add(u32::from(end)))
        .fold(0, u32::saturating_add);
    if count == 0 {
        return true;
    }
    let (mut before, mut given) = (0.0, Length::ZERO);
    let mut next = || {
        before += 1.0;
        let now = Length::from_px(rest.to_px() * (before / f64::from(count)));
        let part = now - given;
        given = now;
        part
    };
    for item in items {
        let (start, end) = count_of(item);
        let (at_start, at_end) = if axes.is_row {
            (&mut item.margin.left, &mut item.margin.right)
        } else {
            (&mut item.margin.top, &mut item.margin.bottom)
        };
        if start {
            *at_start = next();
        }
        if end {
            *at_end = next();
        }
    }
    false
}

/// §9.6: how far the outer edge of an item is from the beginning of its line. Margins that
/// are `auto` get what is left.
fn place_in_line(item: &mut Item<'_>, axes: Axes, line: &Line) -> Length {
    let outer = axes.cross(item.size()) + axes.cross_of(item.margin);
    let rest = line.size - outer;
    if item.has_auto_cross(axes) {
        let boxes = &item.source.style.boxes;
        // The first is where text begins.
        let (mut start, mut end) = if axes.is_row {
            (is_auto(&boxes.margin_top), is_auto(&boxes.margin_bottom))
        } else {
            (is_auto(&boxes.margin_left), is_auto(&boxes.margin_right))
        };
        let begins_at_end = !axes.is_row && axes.cross_flips != axes.is_wrap_reverse;
        if rest < Length::ZERO {
            // It sticks out where text ends.
            (start, end) = (begins_at_end, !begins_at_end);
        }
        let (at_start, at_end) = if axes.is_row {
            (&mut item.margin.top, &mut item.margin.bottom)
        } else {
            (&mut item.margin.left, &mut item.margin.right)
        };
        match (start, end) {
            (true, true) => {
                *at_start += rest.half();
                *at_end += rest - rest.half();
            }
            (true, false) => *at_start += rest,
            _ => *at_end += rest,
        }
        return Length::ZERO;
    }
    match item.place {
        Place::Baseline => line.first.unwrap_or_default() - item.baseline(axes, false),
        Place::LastBaseline => {
            let after = outer - item.baseline(axes, true);
            line.size - line.last.unwrap_or_default() + after - outer
        }
        place => place.spread(rest, 1, item.start).0,
    }
}

/// Which part of a box that is alone goes to the same part of the room.
pub(crate) fn part_at(place: Place, flips: bool) -> Anchor {
    match place {
        Place::Center | Place::Around | Place::Evenly => Anchor::Center,
        Place::Last | Place::LastBaseline if flips => Anchor::Start,
        Place::Last | Place::LastBaseline => Anchor::End,
        _ if flips => Anchor::End,
        _ => Anchor::Start,
    }
}

/// §9.9.3: how much width an item needs in a row, with its margins. `height` is that of
/// the content of the flexbox, if it is known.
async fn contribution(
    cx: &Cx<'_>,
    source: &LayoutBox,
    (id, child): Child<'_>,
    axes: Axes,
    height: Option<Length>,
) -> Widths {
    let (boxes, flex) = (&child.style.boxes, &child.style.flex);
    let edges = Edges::new(child, Length::ZERO);
    let margin = margins(boxes, Length::ZERO);
    let mut room = Room {
        around_height: height,
        ..Room::default()
    };
    // The only line is as high as the flexbox, and so is what is stretched in it.
    if let Some(height) = height.filter(|_| !axes.wraps)
        && align(source, child, axes).0 == Place::Stretch
        && boxes.height == Wanted::Auto
        && !is_auto(&boxes.margin_top)
        && !is_auto(&boxes.margin_bottom)
    {
        let fill = height - margin.down();
        room.decided_height = Some(sizes::filling_down(boxes, &room, &edges, fill));
    }
    // Percentages of the width are of nothing yet, so that they do not count.
    let read = |size: &Wanted, content: Widths| match size {
        Wanted::Length(length) if length.has_percent() => None,
        Wanted::FitContentIn(length) if length.has_percent() => None,
        Wanted::Stretch => None,
        size => sizes::width_of(size, content, boxes, &room, &edges),
    };
    let (content, wanted);
    if let Content::Replaced(natural) = child.content {
        let width = replaced::free_size(child, natural, &room, &edges, true).width;
        content = Widths {
            least: width,
            most: width,
        };
        wanted = replaced::widths(child, natural, &room, &edges);
    } else {
        let inside = sizes::height_inside(child, &room, &edges);
        let inside = engine::widths(cx, id, inside).await;
        content = sizes::with_ratio(inside, boxes, &room, &edges);
        let own = read(&boxes.width, content).unwrap_or(Length::ZERO);
        wanted = Widths {
            least: content.least.max(own),
            most: content.most.max(own),
        };
    }
    let own = read(&boxes.width, content);
    let base = match &flex.basis {
        Wanted::Auto => own,
        basis => read(basis, content),
    };
    // §9.2.3 C: one that follows from the content is as small as that, if the least width is
    // asked for.
    let base = Widths {
        least: base.unwrap_or(content.least),
        most: base.unwrap_or(content.most),
    };
    let most = read(&boxes.max_width, content).unwrap_or(Length::MAX);
    let least = read(&boxes.min_width, content).unwrap_or_else(|| {
        if axes.scrolls(boxes) || boxes.min_width != Wanted::Auto {
            edges.across()
        } else {
            content.least.min(own.unwrap_or(Length::MAX)).min(most)
        }
    });
    let limited = |mut size: Length, base: Length| {
        if flex.grow.0 == 0.0 {
            size = size.min(base);
        }
        if flex.shrink.0 == 0.0 {
            size = size.max(base);
        }
        size.within(least, most).max(edges.across()) + margin.across()
    };
    Widths {
        least: limited(wanted.least, base.least),
        most: limited(wanted.most, base.most),
    }
}

/// §9.9.2: how wide the lines of a column are together. `height` is that of its content, if
/// it is known.
async fn column_widths<'a>(
    cx: &Cx<'a>,
    source: &'a LayoutBox,
    axes: Axes,
    children: Vec<Child<'a>>,
    height: Option<Length>,
) -> Widths {
    let mut all = Widths::default();
    let mut widths = Vec::with_capacity(children.len());
    for (id, child) in &children {
        let one = sizes::widths_outside(cx, *id, child, height).await;
        all.least = all.least.max(one.least);
        all.most = all.most.max(one.most);
        widths.push(one.most);
    }
    let edges = Edges::new(source, Length::ZERO);
    let boxes = &source.style.boxes;
    let limit = || sizes::height_of(&boxes.max_height, boxes, &Room::default(), &edges);
    let breaks_at = height.or_else(|| Some((limit()? - edges.down()).or_zero()));
    let breaks_at = breaks_at.filter(|_| axes.wraps).unwrap_or(Length::MAX);
    let is_baseline = |(_, child): &Child<'_>| {
        matches!(
            align(source, child, axes).0,
            Place::Baseline | Place::LastBaseline
        )
    };
    if breaks_at == Length::MAX && !children.iter().any(is_baseline) {
        return all;
    }
    let (gap, line_gap) = gaps(&source.style.flex, axes, Length::ZERO, height);
    let setting = Setting {
        source,
        axes,
        width: Length::ZERO,
        height,
        line_height: None,
    };
    let mut items = Vec::with_capacity(children.len());
    for ((id, child), width) in children.into_iter().zip(widths) {
        let margin = margins(&child.style.boxes, Length::ZERO).across();
        let width = (width - margin).or_zero();
        items.push(setting.item(cx, (id, child), Some(width)).await);
    }
    let mut lines = lines_of(&items, axes, breaks_at, gap);
    all.most = between(lines.len(), line_gap);
    for line in &mut lines {
        measure(
            line,
            items.get(line.items.clone()).unwrap_or_default(),
            axes,
        );
        all.most += line.size;
    }
    all
}

/// How wide the items are, without the padding and borders of the flexbox: §9.9.1. `height`
/// is that of its content, if it is known.
pub(crate) async fn widths_inside(cx: &Cx<'_>, id: BoxId, height: Option<Length>) -> Widths {
    let mut all = Widths::default();
    let Some(source) = cx.boxes.get(id) else {
        return all;
    };
    let axes = Axes::new(source);
    let (items, _) = items_of(cx, source);
    if axes.is_row {
        let (gap, _) = gaps(&source.style.flex, axes, Length::ZERO, height);
        let gaps = between(items.len(), gap);
        for item in items {
            let Widths { least, most } = contribution(cx, source, item, axes, height).await;
            all.most += most;
            all.least = if axes.wraps {
                all.least.max(least)
            } else {
                all.least + least
            };
        }
        all.most += gaps;
        if !axes.wraps {
            all.least += gaps;
        }
    } else {
        all = column_widths(cx, source, axes, items, height).await;
    }
    Widths {
        least: all.least.or_zero(),
        most: all.most.max(all.least).or_zero(),
    }
}
