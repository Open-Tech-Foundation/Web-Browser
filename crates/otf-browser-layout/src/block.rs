//! Blocks below each other: CSS 2 §8.3.1, §9.4.1 and §10.3.3.

use std::sync::Arc;

use otf_browser_style::values::{AutoLength, TextDirection};

use crate::boxes::{Content, LayoutBox};
use crate::engine::{self, Answer, Cx, Margins, Room};
use crate::sizes::{self, Edges, Height, margins};
use crate::{BoxId, Fragment, Length, Placed, Point, Sides, Size};

/// Lays out a box with blocks in it.
///
/// The margins above the first thing in a block collapse with its own, so where the
/// block begins is only known once something in it is found that keeps them apart. Until
/// then `top` is none, and all in it so far has no height.
pub(crate) async fn lay_out(cx: &Cx<'_>, id: BoxId, room: Room) -> Answer {
    let Some(source) = cx.boxes.get(id) else {
        return Answer {
            fragment: Arc::new(Fragment {
                source: id,
                size: Size::default(),
                border: Sides::default(),
                padding: Sides::default(),
                children: Vec::new(),
            }),
            top: None,
            margins: room.margins,
        };
    };
    let edges = Edges::new(source, room.around_width);
    let width = sizes::width(cx, id, source, &room, &edges).await;
    let height = Height::new(&source.style.boxes, &room, &edges, width);
    let inner = Inner {
        left: edges.left(),
        width: (width - edges.across()).or_zero(),
        // The parts of a page that the layout itself needed do not count.
        height: match source.node {
            None if !source.is_page => room.around_height,
            _ => height
                .definite
                .map(|height| (height - edges.down()).or_zero()),
        },
        direction: source.style.direction.direction,
    };

    let is_independent = source.is_independent();
    let mut flow = Flow {
        top: None,
        end: edges.top(),
        margins: room.margins,
        children: Vec::new(),
    };
    if is_independent || edges.top() > Length::ZERO {
        flow.begin();
    }
    if let Content::Blocks(blocks) = &source.content {
        for &block in blocks {
            if let Some(child) = cx.boxes.get(block).filter(|child| !child.is_apart()) {
                flow.add(cx, block, child, &inner).await;
            }
        }
    }

    // What comes after the last margin decides whether it stays in the box.
    if is_independent || edges.bottom() > Length::ZERO {
        flow.begin();
        flow.end += std::mem::take(&mut flow.margins).length();
        flow.end = flow.end.max(edges.top());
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
    Answer {
        fragment: Arc::new(Fragment {
            source: id,
            size: Size {
                width,
                height: height_with_borders,
            },
            border: edges.border,
            padding: edges.padding,
            children: flow.children,
        }),
        top: flow.top,
        margins: flow.margins,
    }
}

/// The place for what is in a box.
struct Inner {
    left: Length,
    width: Length,
    /// If it is known before the content is laid out.
    height: Option<Length>,
    direction: TextDirection,
}

/// The blocks so far.
struct Flow {
    /// How far the box begins below where its room did, once that is known.
    top: Option<Length>,
    /// Where the last block ended, from the top of the box.
    end: Length,
    /// The margins since then, or since the room began.
    margins: Margins,
    children: Vec<Placed>,
}

impl Flow {
    /// Something keeps the margins so far apart from what follows: the box begins here.
    fn begin(&mut self) {
        if self.top.is_none() {
            self.top = Some(std::mem::take(&mut self.margins).length());
        }
    }

    async fn add(&mut self, cx: &Cx<'_>, id: BoxId, child: &LayoutBox, inner: &Inner) {
        let boxes = &child.style.boxes;
        let mut margin = margins(boxes, inner.width);
        self.margins.add(margin.top);
        // Where it begins needs not be asked if nothing in it can collapse with what is
        // above. Then its answer also counts if only that changes.
        let edges = Edges::new(child, inner.width);
        let begins = child.is_independent() || edges.top() > Length::ZERO;
        let room = Room {
            width: inner.width - margin.across(),
            around_width: inner.width,
            around_height: inner.height,
            decided_width: None,
            decided_height: None,
            margins: if begins {
                Margins::default()
            } else {
                self.margins
            },
        };
        let answer = engine::lay_out(cx, id, room).await;
        let size = answer.fragment.size;

        let top = if begins {
            Some(self.margins.length())
        } else {
            answer.top
        };
        let y = match (top, self.top) {
            // It is what this box begins with.
            (Some(top), None) => {
                self.top = Some(top);
                self.end
            }
            (Some(top), Some(_)) => self.end + top,
            // Its margins collapse through it.
            (None, None) => self.end,
            (None, Some(_)) => self.end + answer.margins.length(),
        };
        if top.is_some() {
            self.end = y + size.height;
        }
        self.margins = answer.margins;
        self.margins.add(margin.bottom);

        // §10.3.3: what is left goes to the margins that are `auto`. Otherwise the box
        // is where text begins.
        let left = (inner.width - size.width - margin.across()).or_zero();
        let is_auto = |margin: &AutoLength| *margin == AutoLength::Auto;
        match (is_auto(&boxes.margin_left), is_auto(&boxes.margin_right)) {
            (true, true) => {
                margin.left = left.half();
                margin.right = left - left.half();
            }
            (true, false) => margin.left = left,
            (false, true) => margin.right = left,
            (false, false) => {}
        }
        let x = match inner.direction {
            TextDirection::Ltr => margin.left,
            TextDirection::Rtl => inner.width - margin.right - size.width,
        };
        self.children.push(Placed {
            at: Point {
                x: inner.left + x,
                y,
            },
            margin,
            fragment: answer.fragment,
        });
    }
}
