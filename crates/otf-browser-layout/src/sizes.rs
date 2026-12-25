//! How wide and high a box is: CSS 2 §10 and CSS Sizing 3 and 4.

use otf_browser_style::BoxStyle;
use otf_browser_style::values::{self, AutoLength, BoxSizing, LengthPercentage, Overflow};

use crate::boxes::{Content, LayoutBox};
use crate::engine::{Cx, Room, Widths, widths, widths_within};
use crate::floats::{Side, cleared};
use crate::positioned::Justify;
use crate::{BoxId, Length, Sides, lines, replaced};

/// The padding and borders of a box.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Edges {
    pub border: Sides,
    pub padding: Sides,
}

impl Edges {
    /// Percentages are of the width of what is around it, also above and below.
    pub fn new(source: &LayoutBox, around_width: Length) -> Self {
        let (boxes, border) = (&source.style.boxes, &source.style.border);
        let padding = |value: &LengthPercentage| Length::of(value, around_width).or_zero();
        Self {
            border: Sides {
                top: Length::from_px(border.top_width.0),
                right: Length::from_px(border.right_width.0),
                bottom: Length::from_px(border.bottom_width.0),
                left: Length::from_px(border.left_width.0),
            },
            padding: Sides {
                top: padding(&boxes.padding_top),
                right: padding(&boxes.padding_right),
                bottom: padding(&boxes.padding_bottom),
                left: padding(&boxes.padding_left),
            },
        }
    }

    pub fn across(&self) -> Length {
        self.border.across() + self.padding.across()
    }

    pub fn down(&self) -> Length {
        self.border.down() + self.padding.down()
    }

    pub fn top(&self) -> Length {
        self.border.top + self.padding.top
    }

    pub fn bottom(&self) -> Length {
        self.border.bottom + self.padding.bottom
    }

    pub fn left(&self) -> Length {
        self.border.left + self.padding.left
    }
}

/// The margins of a box, `auto` ones being zero.
pub(crate) fn margins(boxes: &BoxStyle, around_width: Length) -> Sides {
    let margin = |value: &AutoLength| match value {
        AutoLength::Auto => Length::ZERO,
        AutoLength::Length(length) => Length::of(length, around_width),
    };
    Sides {
        top: margin(&boxes.margin_top),
        right: margin(&boxes.margin_right),
        bottom: margin(&boxes.margin_bottom),
        left: margin(&boxes.margin_left),
    }
}

/// The size with borders for one that a style gives. `edges` is how much padding and
/// borders take in this direction.
pub(crate) fn outer(size: Length, sizing: BoxSizing, edges: Length) -> Length {
    match sizing {
        BoxSizing::Content => size.or_zero() + edges,
        BoxSizing::Border => size.max(edges),
    }
}

/// How one size follows from the other, if the style says so.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ratio {
    /// The width for a height of 1.
    pub ratio: f64,
    /// Whether it is that of the box with borders.
    pub sizing: BoxSizing,
}

impl Ratio {
    /// That of a box that is not replaced.
    pub fn new(boxes: &BoxStyle) -> Option<Self> {
        let (width, height) = boxes.aspect_ratio.ratio?;
        let sizing = if boxes.aspect_ratio.is_auto {
            BoxSizing::Content
        } else {
            boxes.sizing
        };
        Self::checked(width / height, sizing)
    }

    /// One of or without end is none.
    pub fn checked(ratio: f64, sizing: BoxSizing) -> Option<Self> {
        (ratio.is_finite() && ratio > 0.0).then_some(Self { ratio, sizing })
    }

    /// The width with borders for a height with borders.
    pub fn width(self, height: Length, edges: &Edges) -> Length {
        self.follow(height, edges.down(), edges.across(), self.ratio)
    }

    /// The height with borders for a width with borders.
    pub fn height(self, width: Length, edges: &Edges) -> Length {
        self.follow(width, edges.across(), edges.down(), 1.0 / self.ratio)
    }

    /// The same, even if there is no room for the borders in it.
    pub fn bare_height(self, width: Length, edges: &Edges) -> Length {
        match self.sizing {
            BoxSizing::Content => self.height(width, edges),
            BoxSizing::Border => Length::from_px(width.to_px() / self.ratio),
        }
    }

    fn follow(self, from: Length, edges: Length, to_edges: Length, ratio: f64) -> Length {
        match self.sizing {
            BoxSizing::Content => {
                Length::from_px((from - edges).or_zero().to_px() * ratio) + to_edges
            }
            BoxSizing::Border => Length::from_px(from.to_px() * ratio).max(to_edges),
        }
    }
}

/// The width of a box that is not replaced, with borders.
pub(crate) async fn width(
    cx: &Cx<'_>,
    id: BoxId,
    source: &LayoutBox,
    room: &Room,
    edges: &Edges,
) -> Length {
    if let Some(width) = room.decided_width {
        // The columns alone decide about a cell of a table.
        return match room.cell {
            Some(_) => width,
            None => width.max(edges.across()),
        };
    }
    let boxes = &source.style.boxes;
    let fill = room.width.max(edges.across());
    let read = |size: &values::Size, inside: Widths| {
        width_of(
            size,
            with_ratio(inside, boxes, room, edges),
            boxes,
            room,
            edges,
        )
    };

    // A box with a ratio and a height gets its width from them, and is by itself no
    // narrower than what is in it.
    let height = definite_height(boxes, room, edges);
    let from_height = Ratio::new(boxes)
        .filter(|_| matches!(boxes.width, values::Size::Auto))
        .zip(height)
        .map(|(ratio, height)| ratio.width(height, edges));
    let follows_height = from_height.is_some()
        && matches!(boxes.min_width, values::Size::Auto)
        && !scrolls(boxes.overflow_x);
    let stretches = room.justify.is_some_and(Justify::stretches);
    let fits = (room.fits || source.is_table() && !stretches)
        && matches!(boxes.width, values::Size::Auto)
        && from_height.is_none();
    let needs_widths = follows_height
        || fits
        || [&boxes.width, &boxes.min_width, &boxes.max_width]
            .into_iter()
            .any(depends_on_content);
    let inside = if needs_widths {
        widths_within(
            cx,
            id,
            height_inside(source, room, edges),
            room.around_width,
        )
        .await
    } else {
        Widths::default()
    };
    let width = from_height
        .or_else(|| read(&boxes.width, inside))
        .unwrap_or_else(|| {
            if fits {
                let content = with_ratio(inside, boxes, room, edges);
                return content.most.min(fill.max(content.least));
            }
            let (least, most) = limits_from_height(boxes, room, edges);
            fill.within(least, most)
        });
    let least = if follows_height {
        inside.least + edges.across()
    } else {
        read(&boxes.min_width, inside).unwrap_or(Length::ZERO)
    };
    let most = read(&boxes.max_width, inside).unwrap_or(Length::MAX);
    // The least that comes from the content alone gives way to what the page allows.
    let least = if follows_height {
        least.min(most)
    } else {
        least
    };
    width.within(least, most).max(edges.across())
}

/// The width with borders that a value comes to, if it is not automatic. `content` is what
/// the content alone gives, with borders.
pub(crate) fn width_of(
    size: &values::Size,
    content: Widths,
    boxes: &BoxStyle,
    room: &Room,
    edges: &Edges,
) -> Option<Length> {
    let fill = room.width.max(edges.across());
    let fit = |room: Length| content.most.min(room.max(content.least));
    Some(match size {
        values::Size::Auto | values::Size::None | values::Size::Content => return None,
        values::Size::MinContent => content.least,
        values::Size::MaxContent => content.most,
        values::Size::FitContent => fit(fill),
        values::Size::Stretch => fill,
        values::Size::FitContentIn(length) => {
            let length = Length::of(length, room.around_width);
            fit(outer(length, boxes.sizing, edges.across()))
        }
        values::Size::Length(length) => {
            let length = Length::of(length, room.around_width);
            outer(length, boxes.sizing, edges.across())
        }
    })
}

/// The width with borders of a box that fills some room, within its own limits.
pub(crate) async fn filling(
    cx: &Cx<'_>,
    id: BoxId,
    source: &LayoutBox,
    room: &Room,
    edges: &Edges,
) -> Length {
    let boxes = &source.style.boxes;
    let content = match source.content {
        Content::Replaced(natural) => replaced::widths(source, natural, room, edges),
        _ if depends_on_content(&boxes.min_width) || depends_on_content(&boxes.max_width) => {
            let height = height_inside(source, room, edges);
            let inside = widths_within(cx, id, height, room.around_width).await;
            with_ratio(inside, boxes, room, edges)
        }
        _ => Widths::default(),
    };
    let limit = |size| width_of(size, content, boxes, room, edges);
    let least = limit(&boxes.min_width).unwrap_or(Length::ZERO);
    let most = limit(&boxes.max_width).unwrap_or(Length::MAX);
    (room.width.within(least, most)).max(edges.across())
}

/// The limits of an automatic width that follow from those of the height, if there is a
/// ratio.
pub(crate) fn limits_from_height(boxes: &BoxStyle, room: &Room, edges: &Edges) -> (Length, Length) {
    let limit = |size| {
        let height = height_of(size, boxes, room, edges)?;
        Some(Ratio::new(boxes)?.width(height, edges))
    };
    (
        limit(&boxes.min_height).unwrap_or(Length::ZERO),
        limit(&boxes.max_height).unwrap_or(Length::MAX),
    )
}

/// How wide a box is with borders if only what is in it counts, and its ratio.
pub(crate) fn with_ratio(inside: Widths, boxes: &BoxStyle, room: &Room, edges: &Edges) -> Widths {
    if let Some(ratio) = Ratio::new(boxes)
        && let Some(height) = definite_height(boxes, room, edges)
    {
        let width = ratio.width(height, edges);
        return Widths {
            least: width,
            most: width,
        };
    }
    let (least, most) = limits_from_height(boxes, room, edges);
    Widths {
        least: (inside.least + edges.across()).within(least, most),
        most: (inside.most + edges.across()).within(least, most),
    }
}

/// Whether the content can be reached by scrolling in the direction of an `overflow`, so
/// that the box needs not fit it.
pub(crate) fn scrolls(overflow: Overflow) -> bool {
    !matches!(overflow, Overflow::Visible | Overflow::Clip)
}

/// The height of the content of a box, if it is known before that is laid out. A width
/// that follows from it is not looked for.
pub(crate) fn height_inside(source: &LayoutBox, room: &Room, edges: &Edges) -> Option<Length> {
    // The parts of a page that the layout itself needed do not count.
    if source.node.is_none() && !source.is_page {
        return room.around_height;
    }
    if room.is_open {
        return None;
    }
    let height = definite_height(&source.style.boxes, room, edges)?;
    Some((height - edges.down()).or_zero())
}

pub(crate) fn depends_on_content(size: &values::Size) -> bool {
    matches!(
        size,
        values::Size::MinContent
            | values::Size::MaxContent
            | values::Size::FitContent
            | values::Size::FitContentIn(_)
    )
}

/// A height with borders, if it is known without what is in the box.
pub(crate) fn height_of(
    size: &values::Size,
    boxes: &BoxStyle,
    room: &Room,
    edges: &Edges,
) -> Option<Length> {
    match size {
        values::Size::Length(length) if length.has_percent() => {
            let length = Length::of(length, room.around_height?);
            Some(outer(length, boxes.sizing, edges.down()))
        }
        values::Size::Length(length) => {
            let length = Length::of(length, Length::ZERO);
            Some(outer(length, boxes.sizing, edges.down()))
        }
        values::Size::Stretch => {
            let fill = match room.fill_height {
                Some(fill) => fill,
                None => room.around_height? - margins(boxes, room.around_width).down(),
            };
            Some(fill.max(edges.down()))
        }
        _ => None,
    }
}

/// Whether a box in a cell of a table has no height as long as that of the cell is not
/// known: [CSS Tables 3, row layout](https://drafts.csswg.org/css-tables-3/#row-layout).
/// What is in it can be scrolled to, so the cell needs no room for it.
fn waits_for_height(boxes: &BoxStyle) -> bool {
    let is_part = match &boxes.height {
        values::Size::Length(length) => length.has_percent(),
        values::Size::Stretch => true,
        _ => false,
    };
    is_part && matches!(boxes.overflow_y, Overflow::Auto | Overflow::Scroll)
}

/// The height with borders that the style alone gives, within its limits.
pub(crate) fn definite_height(boxes: &BoxStyle, room: &Room, edges: &Edges) -> Option<Length> {
    if room.decided_height.is_some() {
        return room.decided_height;
    }
    if room.ignores_height {
        return None;
    }
    let is_zero = room.awaits_height && waits_for_height(boxes);
    let height = if is_zero {
        edges.down()
    } else {
        height_of(&boxes.height, boxes, room, edges)?
    };
    let least = height_of(&boxes.min_height, boxes, room, edges).unwrap_or(Length::ZERO);
    let most = height_of(&boxes.max_height, boxes, room, edges).unwrap_or(Length::MAX);
    Some(height.within(least, most))
}

/// The height with borders of a box that fills some room by itself, within its limits.
/// There is none if it has a ratio and its width is given.
pub(crate) fn stretched(
    boxes: &BoxStyle,
    room: &Room,
    edges: &Edges,
    fill: Length,
) -> Option<Length> {
    let has_width = !room.fits || !matches!(boxes.width, values::Size::Auto);
    if has_width && Ratio::new(boxes).is_some() {
        return None;
    }
    Some(filling_down(boxes, room, edges, fill))
}

/// The height with borders of a box that fills some room, within its own limits.
pub(crate) fn filling_down(boxes: &BoxStyle, room: &Room, edges: &Edges, fill: Length) -> Length {
    let least = height_of(&boxes.min_height, boxes, room, edges).unwrap_or(Length::ZERO);
    let most = height_of(&boxes.max_height, boxes, room, edges).unwrap_or(Length::MAX);
    fill.within(least, most).max(edges.down())
}

/// What is known of the height of a box before what is in it is laid out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Height {
    /// The height with borders, if what is in it does not matter.
    pub definite: Option<Length>,
    /// Whether what is in it can still make it higher.
    grows: bool,
    least: Length,
    most: Length,
    /// Whether the limits are the height of what is in it.
    least_is_content: bool,
    most_is_content: bool,
}

impl Height {
    pub fn new(boxes: &BoxStyle, room: &Room, edges: &Edges, width: Length) -> Self {
        let limit = |size| height_of(size, boxes, room, edges);
        let mut height = Self {
            definite: definite_height(boxes, room, edges),
            grows: false,
            least: limit(&boxes.min_height).unwrap_or(Length::ZERO),
            most: limit(&boxes.max_height).unwrap_or(Length::MAX),
            least_is_content: depends_on_content(&boxes.min_height),
            most_is_content: depends_on_content(&boxes.max_height),
        };
        // All heights that are not known yet count as `auto`.
        if height.definite.is_none()
            && let Some(ratio) = Ratio::new(boxes)
        {
            let from_width = ratio.height(width, edges);
            height.definite = Some(from_width.within(height.least, height.most));
            height.grows =
                matches!(boxes.min_height, values::Size::Auto) && !scrolls(boxes.overflow_y);
        }
        if room.ignores_height {
            height.definite = Ratio::new(boxes).map(|ratio| ratio.height(width, edges));
            height.grows = false;
            (height.least, height.most) = (Length::ZERO, Length::MAX);
            (height.least_is_content, height.most_is_content) = (false, false);
        }
        height
    }

    /// Whether it is only known once what is in the box is laid out.
    pub fn needs_content(&self) -> bool {
        self.definite.is_none() || self.least_is_content || self.most_is_content
    }

    /// The height with borders that the lines of a column have to fit in, before it is known
    /// how high they are.
    pub fn for_lines(&self) -> Length {
        match self.definite {
            Some(height) if !self.grows => height,
            _ => self.most,
        }
    }

    /// The height with borders, given the one that what is in the box takes.
    pub fn with(&self, content: Length, is_decided: bool) -> Length {
        let height = match self.definite {
            Some(height) if is_decided => return height,
            Some(height) if self.grows => height.max(content.min(self.most)),
            Some(height) => height,
            None => content,
        };
        let least = if self.least_is_content {
            content
        } else {
            self.least
        };
        let most = if self.most_is_content {
            content
        } else {
            self.most
        };
        height.within(least, most)
    }
}

/// How wide what is in a box is, without its padding and borders. `height` is that of the
/// content, if it is known.
pub(crate) async fn widths_inside(cx: &Cx<'_>, id: BoxId, height: Option<Length>) -> Widths {
    let mut all = Widths::default();
    if let Some(source) = cx.boxes.get(id)
        && let Some(lines) = lines::of(source)
    {
        return lines::widths(cx, source, lines, height).await;
    }
    let Some(LayoutBox {
        content: Content::Blocks(blocks),
        style,
        ..
    }) = cx.boxes.get(id)
    else {
        return all;
    };
    let direction = style.direction.direction;
    // How much the floating boxes take that can stand beside each other.
    let (mut left, mut right) = (Length::ZERO, Length::ZERO);
    for &block in blocks {
        let Some(child) = cx.boxes.get(block).filter(|child| !child.is_positioned()) else {
            continue;
        };
        let boxes = &child.style.boxes;
        let (clears_left, clears_right) = cleared(boxes.clear, direction);
        if clears_left {
            left = Length::ZERO;
        }
        if clears_right {
            right = Length::ZERO;
        }
        let Widths { least, most } = widths_outside(cx, block, child, height).await;
        all.least = all.least.max(least.or_zero());
        match Side::new(boxes.float, direction).filter(|_| child.is_apart()) {
            Some(Side::Left) => left += most.or_zero(),
            Some(Side::Right) => right += most.or_zero(),
            None => {
                let most = if child.is_independent() {
                    let margin = margins(boxes, Length::ZERO);
                    let side = |float: Length, margin: Length| {
                        if margin < Length::ZERO {
                            float + margin
                        } else {
                            float.max(margin)
                        }
                    };
                    let sides = side(left, margin.left) + side(right, margin.right);
                    most - margin.across() + sides
                } else {
                    most
                };
                all.most = all.most.max(most);
                all.most = all.most.max(left + right);
                (left, right) = (Length::ZERO, Length::ZERO);
            }
        }
        all.most = all.most.max(left + right);
    }
    all
}

/// How wide a box makes the one around it, with its margins. Percentages are not known
/// yet: they count as zero, or as `auto` for a width. Those of `around_height` are, if it
/// is known.
pub(crate) async fn widths_outside(
    cx: &Cx<'_>,
    id: BoxId,
    source: &LayoutBox,
    around_height: Option<Length>,
) -> Widths {
    let room = Room {
        around_height,
        ..Room::default()
    };
    let edges = Edges::new(source, Length::ZERO);
    widths_in(cx, id, source, &room, &edges).await
}

/// The same, if more than that is known of its height. `edges` are those without any width
/// around it.
pub(crate) async fn widths_in(
    cx: &Cx<'_>,
    id: BoxId,
    source: &LayoutBox,
    room: &Room,
    edges: &Edges,
) -> Widths {
    let boxes = &source.style.boxes;
    let height = height_inside(source, room, edges);
    let margin = margins(boxes, Length::ZERO).across();
    if let Content::Replaced(natural) = source.content {
        let widths = replaced::widths(source, natural, room, edges);
        return Widths {
            least: widths.least + margin,
            most: widths.most + margin,
        };
    }

    let is_known =
        |size: &values::Size| matches!(size, values::Size::Length(length) if !length.has_percent());
    let inside = if is_known(&boxes.width) && !source.is_table() {
        // What is in it may still matter for the limits.
        if depends_on_content(&boxes.min_width) || depends_on_content(&boxes.max_width) {
            widths(cx, id, height).await
        } else {
            Widths::default()
        }
    } else {
        widths(cx, id, height).await
    };
    let Widths { least, most } = with_ratio(inside, boxes, room, edges);
    let read = |size: &values::Size| -> Option<Widths> {
        Some(match size {
            values::Size::Length(length) if !length.has_percent() => {
                let length = Length::of(length, Length::ZERO);
                let width = outer(length, boxes.sizing, edges.across());
                Widths {
                    least: width,
                    most: width,
                }
            }
            values::Size::MinContent => Widths { least, most: least },
            values::Size::MaxContent => Widths { least: most, most },
            values::Size::FitContent => Widths { least, most },
            values::Size::FitContentIn(length) if !length.has_percent() => {
                let length = Length::of(length, Length::ZERO);
                let width = outer(length, boxes.sizing, edges.across());
                Widths {
                    least,
                    most: most.min(width.max(least)),
                }
            }
            _ => return None,
        })
    };
    let mut widths = read(&boxes.width).unwrap_or(Widths { least, most });
    let follows_height = matches!(boxes.width, values::Size::Auto)
        && Ratio::new(boxes).is_some()
        && definite_height(boxes, room, edges).is_some();
    if follows_height && matches!(boxes.min_width, values::Size::Auto) && !scrolls(boxes.overflow_x)
    {
        let content = inside.least + edges.across();
        widths.least = widths.least.max(content);
        widths.most = widths.most.max(content);
    }
    if let Some(limit) = read(&boxes.max_width) {
        widths.least = widths.least.min(limit.least);
        widths.most = widths.most.min(limit.most);
    }
    if let Some(limit) = read(&boxes.min_width) {
        widths.least = widths.least.max(limit.least);
        widths.most = widths.most.max(limit.most);
    }
    if source.is_table() {
        // It is never narrower than its cells.
        widths.least = widths.least.max(least);
        widths.most = widths.most.max(least);
    }
    Widths {
        least: widths.least.max(edges.across()) + margin,
        most: widths.most.max(edges.across()) + margin,
    }
}
