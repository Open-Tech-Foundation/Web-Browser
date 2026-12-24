//! Where floating boxes are, and the room they leave: CSS 2 §9.5.

use std::sync::Arc;

use otf_browser_style::values::{Clear, Float, TextDirection};

use crate::Length;

/// The side of a floating box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
}

impl Side {
    pub fn new(float: Float, direction: TextDirection) -> Option<Self> {
        match (float, direction) {
            (Float::None, _) => None,
            (Float::Left, _)
            | (Float::InlineStart, TextDirection::Ltr)
            | (Float::InlineEnd, TextDirection::Rtl) => Some(Self::Left),
            _ => Some(Self::Right),
        }
    }
}

/// Whether a box goes below the floating ones on the left, and on the right.
pub(crate) fn cleared(clear: Clear, direction: TextDirection) -> (bool, bool) {
    match (clear, direction) {
        (Clear::None, _) => (false, false),
        (Clear::Both, _) => (true, true),
        (Clear::Left, _)
        | (Clear::InlineStart, TextDirection::Ltr)
        | (Clear::InlineEnd, TextDirection::Rtl) => (true, false),
        _ => (false, true),
    }
}

/// A floating box with its margins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FloatBox {
    pub side: Side,
    pub left: Length,
    pub right: Length,
    pub top: Length,
    /// Not above the top.
    pub bottom: Length,
}

impl FloatBox {
    /// The same, seen from a place that is so much to the left of and above the one it is
    /// seen from now.
    pub fn seen_from(self, x: Length, y: Length) -> Self {
        Self {
            side: self.side,
            left: self.left + x,
            right: self.right + x,
            top: self.top + y,
            bottom: self.bottom + y,
        }
    }
}

/// Floating boxes, in the order of the document. Adding one leaves the copies as they are,
/// and copying is cheap.
#[derive(Clone, Debug, Default)]
pub(crate) struct Floats {
    last: Option<Arc<Node>>,
    /// Where those in the list are seen from.
    x: Length,
    y: Length,
}

#[derive(Debug)]
struct Node {
    float: FloatBox,
    before: Option<Arc<Node>>,
    /// The lowest top edge of this one and those before.
    top: Length,
    /// The lowest bottom edges of those on the left, and on the right.
    left_end: Option<Length>,
    right_end: Option<Length>,
}

impl Node {
    fn end(&self) -> Option<Length> {
        self.left_end.max(self.right_end)
    }
}

impl Drop for Node {
    /// One at a time: a page decides how many there are.
    fn drop(&mut self) {
        let mut next = self.before.take();
        while let Some(mut node) = next.and_then(Arc::into_inner) {
            next = node.before.take();
        }
    }
}

/// The room between floating boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Gap {
    pub left: Length,
    pub right: Length,
    /// Where the first of those that make it narrower ends. None if none do.
    pub next: Option<Length>,
}

impl Gap {
    pub fn width(&self) -> Length {
        self.right - self.left
    }

    /// If floating boxes leave less than nothing, there is nothing on the side where text
    /// begins.
    pub fn or_empty(self, is_rtl: bool) -> Self {
        if self.left <= self.right || self.next.is_none() {
            return self;
        }
        let at = if is_rtl { self.right } else { self.left };
        Self {
            left: at,
            right: at,
            ..self
        }
    }
}

impl Floats {
    /// The same ones, seen from a place that is so much to the right and below.
    pub fn shifted(&self, x: Length, y: Length) -> Self {
        Self {
            last: self.last.clone(),
            x: self.x - x,
            y: self.y - y,
        }
    }

    pub fn push(&mut self, float: FloatBox) {
        let float = float.seen_from(-self.x, -self.y);
        let before = self.last.take();
        let (mut left_end, mut right_end) = before
            .as_ref()
            .map_or((None, None), |node| (node.left_end, node.right_end));
        let end = match float.side {
            Side::Left => &mut left_end,
            Side::Right => &mut right_end,
        };
        *end = (*end).max(Some(float.bottom));
        self.last = Some(Arc::new(Node {
            float,
            top: before
                .as_ref()
                .map_or(float.top, |node| node.top.max(float.top)),
            left_end,
            right_end,
            before,
        }));
    }

    /// Those that reach below `from`, the last one first.
    fn below(&self, from: Length) -> impl Iterator<Item = FloatBox> + '_ {
        let (x, y) = (self.x, self.y);
        let next = move |node: Option<&'_ Arc<Node>>| {
            node.filter(|node| node.end().is_some_and(|end| end + y > from))
                .cloned()
        };
        let mut node = next(self.last.as_ref());
        std::iter::from_fn(move || {
            let found = node.take()?;
            node = next(found.before.as_ref());
            Some(found.float.seen_from(x, y))
        })
        .filter(move |float| float.bottom > from)
    }

    /// Whether it makes no difference which of the two there are for what is not above
    /// `from`.
    pub fn is_same(&self, other: &Self, from: Length) -> bool {
        self.below(from).eq(other.below(from))
    }

    /// The end of the lowest one on these sides.
    pub fn end(&self, (left, right): (bool, bool)) -> Option<Length> {
        let last = self.last.as_ref()?;
        let left = last.left_end.filter(|_| left);
        Some(left.max(last.right_end.filter(|_| right))? + self.y)
    }

    /// The room from `left` to `right` at the height `from`, and as far down as `to`.
    pub fn gap(&self, from: Length, to: Length, left: Length, right: Length) -> Gap {
        let mut gap = Gap {
            left,
            right,
            next: None,
        };
        for float in self.below(from) {
            let has_width = float.left < float.right;
            let is_beside = has_width && (float.top < to || float.top <= from);
            let is_narrower = match float.side {
                Side::Left => float.right > left,
                Side::Right => float.left < right,
            };
            if !is_beside || !is_narrower {
                continue;
            }
            match float.side {
                Side::Left => gap.left = gap.left.max(float.right),
                Side::Right => gap.right = gap.right.min(float.left),
            }
            gap.next = Some(gap.next.map_or(float.bottom, |next| next.min(float.bottom)));
        }
        gap
    }

    /// The left and top edge of a new floating box of some width that is between `left`
    /// and `right`, and not above `from`.
    pub fn place(
        &self,
        side: Side,
        width: Length,
        from: Length,
        (left, right): (Length, Length),
        is_rtl: bool,
    ) -> (Length, Length) {
        // Not above an earlier one.
        let mut y = self
            .last
            .as_ref()
            .map_or(from, |node| from.max(node.top + self.y));
        loop {
            let gap = self.gap(y, y, left, right).or_empty(is_rtl);
            match gap.next {
                Some(next) if width > gap.width() => y = next,
                _ => {
                    let x = match side {
                        Side::Left => gap.left,
                        Side::Right => gap.right - width,
                    };
                    return (x, y);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(px: i32) -> Length {
        Length::from_px(f64::from(px))
    }

    fn add(floats: &mut Floats, side: Side, width: i32, height: i32, from: i32) -> (f64, f64) {
        let (x, y) = floats.place(side, px(width), px(from), (px(0), px(100)), false);
        floats.push(FloatBox {
            side,
            left: x,
            right: x + px(width),
            top: y,
            bottom: y + px(height),
        });
        (x.to_px(), y.to_px())
    }

    #[test]
    fn stack_beside_and_below_each_other() {
        let mut floats = Floats::default();
        assert_eq!(add(&mut floats, Side::Left, 40, 20, 0), (0.0, 0.0));
        assert_eq!(add(&mut floats, Side::Left, 40, 10, 0), (40.0, 0.0));
        // No room beside them until the second one ends.
        assert_eq!(add(&mut floats, Side::Right, 50, 10, 0), (50.0, 10.0));
        // Not above the one before, though there is room.
        assert_eq!(add(&mut floats, Side::Left, 5, 10, 0), (40.0, 10.0));
        // Wider than all the room: below everything.
        assert_eq!(add(&mut floats, Side::Right, 150, 10, 0), (-50.0, 20.0));
        assert_eq!(floats.end((true, false)), Some(px(20)));
        assert_eq!(floats.end((true, true)), Some(px(30)));
        assert_eq!(floats.end((false, false)), None);
    }

    #[test]
    fn only_those_that_reach_down_matter() {
        let (mut one, mut two) = (Floats::default(), Floats::default());
        add(&mut one, Side::Left, 10, 10, 0);
        add(&mut one, Side::Left, 10, 30, 0);
        add(&mut two, Side::Left, 10, 30, 0);
        assert!(!one.is_same(&two, px(5)));
        assert!(!one.is_same(&two, px(10)));
        let moved = two.shifted(px(-10), px(0));
        assert!(!one.is_same(&moved, px(9)));
        assert!(one.is_same(&moved, px(10)));
        assert!(one.is_same(&Floats::default(), px(30)));
    }

    #[test]
    fn many_are_freed() {
        let mut floats = Floats::default();
        for _ in 0..300_000 {
            floats.push(FloatBox {
                side: Side::Left,
                left: px(0),
                right: px(1),
                top: px(0),
                bottom: px(1),
            });
        }
        drop(floats);
    }
}
