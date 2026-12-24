//! Images and the like: CSS 2 §10.3.2, §10.4 and §10.6.2.

use std::sync::Arc;

use otf_browser_style::values::{self, BoxSizing};

use crate::boxes::{Content, LayoutBox};
use crate::engine::{Answer, Cx, Room, Widths};
use crate::sizes::{self, Edges, Ratio, outer};
use crate::{BoxId, Fragment, Length, Natural, Size};

/// The size of something that says nothing of its own.
const DEFAULT: (f64, f64) = (300.0, 150.0);

pub(crate) async fn lay_out(cx: &Cx<'_>, id: BoxId, room: Room) -> Answer {
    let mut fragment = Fragment::new(id, Size::default());
    if let Some(source) = cx.boxes.get(id)
        && let Content::Replaced(natural) = source.content
    {
        let edges = Edges::new(source, room.around_width);
        fragment.size = size(source, natural, &room, &edges);
        fragment.border = edges.border;
        fragment.padding = edges.padding;
    }
    Answer::new(fragment, Some(room.margins.length()))
}

/// The ratio that counts for it.
pub(crate) fn ratio_of(source: &LayoutBox, natural: Natural) -> Option<Ratio> {
    let boxes = &source.style.boxes;
    match boxes.aspect_ratio.ratio {
        // `auto` prefers that of the image.
        Some(_) if !boxes.aspect_ratio.is_auto || natural.ratio.is_none() => Ratio::new(boxes),
        _ => natural
            .ratio
            .and_then(|r| Ratio::checked(r, BoxSizing::Content)),
    }
}

/// Its size with borders, as if its style said nothing of its width, or of its height.
pub(crate) fn free_size(
    source: &LayoutBox,
    natural: Natural,
    room: &Room,
    edges: &Edges,
    is_across: bool,
) -> Size {
    let mut free = source.clone();
    let boxes = Arc::make_mut(&mut free.style.boxes);
    let (own, least, most) = if is_across {
        (&mut boxes.width, &mut boxes.min_width, &mut boxes.max_width)
    } else {
        (
            &mut boxes.height,
            &mut boxes.min_height,
            &mut boxes.max_height,
        )
    };
    (*own, *least, *most) = (values::Size::Auto, values::Size::Auto, values::Size::None);
    size(&free, natural, room, edges)
}

/// Its size with borders.
fn size(source: &LayoutBox, natural: Natural, room: &Room, edges: &Edges) -> Size {
    let boxes = &source.style.boxes;
    let ratio = ratio_of(source, natural);
    let (own_width, own_height) = (
        natural
            .width
            .map(|w| Length::from_px(w).or_zero() + edges.across()),
        natural
            .height
            .map(|h| Length::from_px(h).or_zero() + edges.down()),
    );
    // A ratio from the style goes before the height of the image.
    let is_own_ratio =
        natural.ratio.is_some() && ratio.is_some_and(|r| Some(r.ratio) == natural.ratio);
    // What is in it is as wide as it would be by itself.
    let height_of = |size: &values::Size| sizes::height_of(size, boxes, room, edges);
    let limits_down = (
        height_of(&boxes.min_height)
            .unwrap_or(Length::ZERO)
            .max(edges.down()),
        height_of(&boxes.max_height).unwrap_or(Length::MAX),
    );
    let by_itself = own_width
        .or_else(|| Some(ratio?.width(own_height?, edges)))
        .unwrap_or(Length::from_px(DEFAULT.0) + edges.across());
    let with_height = ratio.and_then(|ratio| {
        if let Some(height) = room.decided_height {
            return Some(ratio.width(height, edges));
        }
        let height = height_of(&boxes.height).unwrap_or(ratio.height(by_itself, edges));
        let within = height.within(limits_down.0, limits_down.1);
        let is_same = height_of(&boxes.height).is_none() && within == height;
        (!is_same).then(|| ratio.width(within, edges))
    });
    let fitting = with_height.unwrap_or(by_itself);
    let fill = room.width.max(edges.across());
    let width_of = |size: &values::Size| -> Option<Length> {
        let known = |length| {
            outer(
                Length::of(length, room.around_width),
                boxes.sizing,
                edges.across(),
            )
        };
        Some(match size {
            values::Size::Auto | values::Size::None | values::Size::Content => return None,
            values::Size::MinContent | values::Size::MaxContent | values::Size::FitContent => {
                fitting
            }
            values::Size::Stretch => fill,
            values::Size::FitContentIn(length) => fitting.min(known(length)),
            values::Size::Length(length) => known(length),
        })
    };
    let limits = Limits {
        width: (
            width_of(&boxes.min_width)
                .unwrap_or(Length::ZERO)
                .max(edges.across()),
            width_of(&boxes.max_width).unwrap_or(Length::MAX),
        ),
        height: limits_down,
    };
    let width = room
        .decided_width
        .or_else(|| width_of(&boxes.width).map(|width| limits.of_width(width)));
    let height = room
        .decided_height
        .or_else(|| height_of(&boxes.height).map(|height| limits.of_height(height)));
    let default_height = Length::from_px(DEFAULT.1) + edges.down();
    let (width, height) = match (width, height) {
        (Some(width), Some(height)) => (width, height),
        (Some(width), None) => {
            let height = ratio.map(|ratio| ratio.height(width, edges));
            let height = height.or(own_height).unwrap_or(default_height);
            (width, limits.of_height(height))
        }
        (None, Some(height)) => {
            let width = ratio.map(|ratio| ratio.width(height, edges));
            (limits.of_width(width.unwrap_or(by_itself)), height)
        }
        (None, None) => {
            // With a ratio alone it takes the room there is, like a block.
            let has_size = own_width.is_some() || own_height.is_some();
            let width = if ratio.is_some() && !has_size {
                fill
            } else {
                by_itself
            };
            let height = match ratio {
                Some(ratio) if !is_own_ratio || own_width.is_none() || own_height.is_none() => {
                    ratio.height(width, edges)
                }
                _ => own_height.unwrap_or(default_height),
            };
            match ratio {
                Some(ratio) => limits.of_both(width, height, ratio, edges),
                None => (limits.of_width(width), limits.of_height(height)),
            }
        }
    };
    Size { width, height }
}

/// The least and the greatest size, with borders.
struct Limits {
    width: (Length, Length),
    height: (Length, Length),
}

impl Limits {
    fn of_width(&self, width: Length) -> Length {
        width.within(self.width.0, self.width.1)
    }

    fn of_height(&self, height: Length) -> Length {
        height.within(self.height.0, self.height.1)
    }

    /// The table of CSS 2 §10.4: keeps the ratio as far as the limits let it.
    fn of_both(
        &self,
        width: Length,
        height: Length,
        ratio: Ratio,
        edges: &Edges,
    ) -> (Length, Length) {
        let (within_width, within_height) = (self.of_width(width), self.of_height(height));
        let follow_width = (
            within_width,
            self.of_height(ratio.height(within_width, edges)),
        );
        let follow_height = (
            self.of_width(ratio.width(within_height, edges)),
            within_height,
        );
        match (within_width.cmp(&width), within_height.cmp(&height)) {
            (std::cmp::Ordering::Equal, std::cmp::Ordering::Equal) => (width, height),
            (_, std::cmp::Ordering::Equal) => follow_width,
            (std::cmp::Ordering::Equal, _) => follow_height,
            // Both are too large or too small: the one that is further off counts.
            (across, down) if across == down => {
                let is_smaller = across == std::cmp::Ordering::Less;
                let width_wins = (follow_width.0 <= follow_height.0) == is_smaller;
                if width_wins {
                    follow_width
                } else {
                    follow_height
                }
            }
            _ => (within_width, within_height),
        }
    }
}

/// How wide it makes what is around it, with borders.
pub(crate) fn widths(source: &LayoutBox, natural: Natural, edges: &Edges) -> Widths {
    let is_percent = |size: &values::Size| match size {
        values::Size::Length(length) => length.has_percent(),
        values::Size::Stretch => true,
        _ => false,
    };
    let boxes = &source.style.boxes;
    let shrinks = is_percent(&boxes.width) || is_percent(&boxes.max_width);
    // The percentage is of nothing yet, so without it.
    let mut free = source.clone();
    if shrinks {
        let boxes = Arc::make_mut(&mut free.style.boxes);
        if is_percent(&boxes.width) {
            boxes.width = values::Size::Auto;
        }
        if is_percent(&boxes.max_width) {
            boxes.max_width = values::Size::None;
        }
    }
    let most = size(&free, natural, &Room::default(), edges).width;
    // One that shrinks with what is around it does not hold that open.
    let least = match &boxes.min_width {
        _ if !shrinks => most,
        values::Size::Length(length) if !length.has_percent() => outer(
            Length::of(length, Length::ZERO),
            boxes.sizing,
            edges.across(),
        ),
        _ => edges.across(),
    };
    Widths { least, most }
}
