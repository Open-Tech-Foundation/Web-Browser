use std::sync::Arc;

use crate::{BoxId, Point, Sides, Size};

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
    /// What is in it, in the order of the document.
    pub children: Vec<Placed>,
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
