use std::sync::Arc;

use crate::text::Run;
use crate::{BoxId, Length, Point, Sides, Size};

/// A box, or a part of one, laid out.
///
/// It does not know where it is, so it can be used again when it moves.
#[derive(Debug, PartialEq, Eq)]
pub struct Fragment {
    /// What it is a part of.
    pub source: BoxId,
    /// Its size, with padding and borders.
    pub size: Size,
    /// The widths of its borders.
    pub border: Sides,
    /// Its padding.
    pub padding: Sides,
    /// The height of the captions of a table above its borders, and of those below.
    pub captions: (Length, Length),
    /// How far what is in it sticks out of its padding on each side, whether that is seen
    /// or not. In a box that scrolls, padding at the end counts too.
    pub reach: Sides,
    /// How much of its left and right hangs out of a line: spaces, which nobody scrolls to.
    pub(crate) hangs: (Length, Length),
    /// The baselines of its first and its last line, from its top.
    pub baselines: Option<(Length, Length)>,
    /// Whether these are only of tables, by which a block in a line is not aligned.
    pub has_only_tables: bool,
    /// The text, if it is a part of a line, with places from its own corner.
    pub text: Option<Run>,
    /// What is in it, in the order of the document. In a line, inline boxes come before
    /// what is in them, and are not around it. Absolutely positioned boxes come last, in
    /// the box that they refer to.
    pub children: Vec<Placed>,
}

impl Fragment {
    /// One with nothing in it.
    pub(crate) fn new(source: BoxId, size: Size) -> Self {
        Self {
            source,
            size,
            border: Sides::default(),
            padding: Sides::default(),
            captions: <_>::default(),
            reach: Sides::default(),
            hangs: <_>::default(),
            baselines: None,
            has_only_tables: false,
            text: None,
            children: Vec::new(),
        }
    }
}

/// A fragment in another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// Where its top left corner is, borders included, from that of the one around it.
    pub at: Point,
    /// The margins that it got. Those above and below can collapse with others, so they
    /// do not say how far away those are.
    pub margin: Sides,
    /// What is there.
    pub fragment: Arc<Fragment>,
}

impl Drop for Fragment {
    /// Goes through a list: a page decides how many are inside each other.
    fn drop(&mut self) {
        let mut rest = std::mem::take(&mut self.children);
        while let Some(placed) = rest.pop() {
            if let Some(mut fragment) = Arc::into_inner(placed.fragment) {
                rest.append(&mut fragment.children);
            }
        }
    }
}
