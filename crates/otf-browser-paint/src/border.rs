//! The lines of borders.

use otf_2d_engine_color::Color;
use otf_2d_engine_geom::{Path, PathBuilder, Point, Rect};
use otf_browser_style::values::BorderStyle;

use crate::color::darker;

/// One side of a border, with its width in pixels of the screen.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Side {
    pub width: f64,
    pub style: BorderStyle,
    pub color: Color,
}

/// A line of dashes or dots.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dashes {
    pub from: Point,
    pub to: Point,
    pub width: f64,
    /// How long each is, and the gap after it. Dots have no length.
    pub lengths: (f64, f64),
    pub color: Color,
}

/// The shapes that a border is made of.
#[derive(Debug, Default)]
pub(crate) struct Shapes {
    /// What is filled, by colour: what has the same colour is one shape, so that no line is
    /// seen where two sides meet.
    pub fills: Vec<(Color, Path)>,
    pub dashes: Vec<Dashes>,
}

/// The border of a box, the sides being the top, right, bottom and left one. Dashes that are
/// not in `view` can be left out.
pub(crate) fn shapes(outer: Rect, sides: &[Side; 4], view: Rect) -> Shapes {
    let mut fills: Vec<(Color, PathBuilder)> = Vec::new();
    let mut dashes = Vec::new();
    for (at, side) in sides.iter().enumerate() {
        if side.width <= 0.0 || side.color.is_transparent() {
            continue;
        }
        // The top and the left side get the shadow of what looks sunk.
        let is_first = matches!(at, 0 | 3);
        let dark = darker(side.color);
        let shaded = |is_dark: bool| if is_dark { dark } else { side.color };
        let part = |of: f64| (side.width / of).round() / side.width;
        let mut fill = |from: f64, to: f64, color: Color| {
            let corners = band(outer, sides, at, from, to);
            let found = fills.iter().position(|(other, _)| *other == color);
            let place = found.unwrap_or(fills.len());
            if found.is_none() {
                fills.push((color, PathBuilder::new()));
            }
            if let Some((_, path)) = fills.get_mut(place) {
                let [first, rest @ ..] = corners;
                path.move_to(first);
                for corner in rest {
                    path.line_to(corner);
                }
                path.close();
            }
        };
        match side.style {
            BorderStyle::None | BorderStyle::Hidden => {}
            BorderStyle::Double if side.width >= 3.0 => {
                fill(0.0, part(3.0), side.color);
                fill(1.0 - part(3.0), 1.0, side.color);
            }
            BorderStyle::Solid | BorderStyle::Double => fill(0.0, 1.0, side.color),
            BorderStyle::Inset => fill(0.0, 1.0, shaded(is_first)),
            BorderStyle::Outset => fill(0.0, 1.0, shaded(!is_first)),
            BorderStyle::Groove | BorderStyle::Ridge => {
                let is_dark = is_first == (side.style == BorderStyle::Groove);
                fill(0.0, part(2.0), shaded(is_dark));
                fill(part(2.0), 1.0, shaded(!is_dark));
            }
            BorderStyle::Dashed | BorderStyle::Dotted => match line(outer, side, at, view) {
                Some(line) => dashes.push(line),
                None => fill(0.0, 1.0, side.color),
            },
        }
    }
    Shapes {
        fills: fills
            .into_iter()
            .map(|(color, path)| (color, path.build()))
            .collect(),
        dashes,
    }
}

/// The part of a side between two fractions of its width, from the outside. It ends where it
/// meets the sides beside it.
fn band(outer: Rect, sides: &[Side; 4], at: usize, from: f64, to: f64) -> [Point; 4] {
    let [top, right, bottom, left] = sides.map(|side| side.width);
    let inset = |by: f64| {
        let (x0, x1) = (outer.x0 + left * by, outer.x1 - right * by);
        let (y0, y1) = (outer.y0 + top * by, outer.y1 - bottom * by);
        [
            Point::new(x0, y0),
            Point::new(x1, y0),
            Point::new(x1, y1),
            Point::new(x0, y1),
        ]
    };
    let ([a, b, c, d], [e, f, g, h]) = (inset(from), inset(to));
    match at {
        0 => [a, b, f, e],
        1 => [b, c, g, f],
        2 => [c, d, h, g],
        _ => [d, a, e, h],
    }
}

/// The dashes of a side, or nothing if it is too short for them.
fn line(outer: Rect, side: &Side, at: usize, view: Rect) -> Option<Dashes> {
    let Side {
        width,
        style,
        color,
    } = *side;
    let half = width / 2.0;
    let is_across = matches!(at, 0 | 2);
    let (mut from, to, seen) = if is_across {
        (outer.x0, outer.x1, (view.x0, view.x1))
    } else {
        (outer.y0, outer.y1, (view.y0, view.y1))
    };
    let length = to - from;
    // A dot of one pixel is a square.
    let is_round = style == BorderStyle::Dotted && width > 1.0;
    let (dash, gap) = match style {
        BorderStyle::Dotted => (width, width),
        _ if width < 3.0 => (width * 3.0, width * 2.0),
        _ => (width * 2.0, width),
    };
    // One at each end, and as many between as make the gaps most like that.
    let gaps = ((length - dash) / (dash + gap)).round();
    if gaps < 1.0 || length < dash * 2.0 + 1.0 {
        return None;
    }
    let period = ((length - dash) / gaps).max(dash);
    // Those before the area that is seen are left out.
    let skipped = ((seen.0 - from) / period).floor() - 1.0;
    if skipped > 0.0 {
        from += skipped * period;
    }
    let end = to.min(seen.1 + period);
    let (from, end, lengths) = if is_round {
        (from + half, end.min(to - half), (0.0, period))
    } else {
        (from, end, (dash, period - dash))
    };
    // The last dot has its middle at the end, where rounding must not lose it.
    let end = if is_round { end + 0.01 } else { end };
    if end <= from {
        return None;
    }
    let point = |along: f64| match at {
        0 => Point::new(along, outer.y0 + half),
        1 => Point::new(outer.x1 - half, along),
        2 => Point::new(along, outer.y1 - half),
        _ => Point::new(outer.x0 + half, along),
    };
    Some(Dashes {
        from: point(from),
        to: point(end),
        width,
        lengths,
        color,
    })
}
