//! The lines of borders.

use otf_2d_engine_color::Color;
use otf_2d_engine_geom::{Path, PathBuilder, Point, Rect};
use otf_browser_style::values::BorderStyle;

use crate::color::darker;
use crate::corners::Round;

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

/// A part of a border with round corners.
#[derive(Debug)]
pub(crate) struct Ring {
    pub color: Color,
    pub shape: RingShape,
    /// The sides that it is of, unless it is of all.
    pub within: Option<Path>,
}

#[derive(Debug)]
pub(crate) enum RingShape {
    /// What is between two lines, by the even-odd rule.
    Fill(Path),
    /// A line of this width, of dashes so long and gaps so long. Dots have no length.
    Line {
        path: Path,
        width: f64,
        lengths: (f64, f64),
        count: f64,
    },
}

/// More dashes than this in one border are not told apart from a line.
const MAX_DASHES: f64 = 20_000.0;

/// What is drawn of one side: from which part of its width to which, and in which colour.
#[derive(Clone, Copy, PartialEq)]
struct Band {
    from: f64,
    to: f64,
    color: Color,
    /// The style and the width, if it is a line of dashes.
    dashes: Option<(BorderStyle, f64)>,
}

/// The border of a box with round corners, the sides being the top, right, bottom and left
/// one.
pub(crate) fn rings(outer: &Round, sides: &[Side; 4]) -> Vec<Ring> {
    // What looks the same is one shape, so that no line is seen where two sides meet.
    let mut bands: Vec<(Band, [bool; 4])> = Vec::new();
    for (at, side) in sides.iter().enumerate() {
        if side.width <= 0.0 || side.color.is_transparent() {
            continue;
        }
        for band in bands_of(side, matches!(at, 0 | 3)).into_iter().flatten() {
            let found = bands.iter().position(|(other, _)| *other == band);
            let place = found.unwrap_or(bands.len());
            if found.is_none() {
                bands.push((band, [false; 4]));
            }
            if let Some(is_of) = bands.get_mut(place).and_then(|(_, of)| of.get_mut(at)) {
                *is_of = true;
            }
        }
    }
    let widths = sides.map(|side| side.width);
    let line = |part: f64| outer.inset(widths.map(|width| width * part));
    let ring = |(band, is_of): (Band, [bool; 4])| {
        let mut all = is_of.iter().zip(widths);
        let is_all = all.all(|(is, width)| *is || width <= 0.0);
        let dashed = band
            .dashes
            .and_then(|(style, width)| dashed(&line(0.5), style, width));
        let shape = dashed.unwrap_or_else(|| {
            let mut path = PathBuilder::new();
            line(band.from).add_to(&mut path);
            line(band.to).add_to(&mut path);
            RingShape::Fill(path.build())
        });
        Ring {
            color: band.color,
            shape,
            within: (!is_all).then(|| wedges(outer.rect, widths, is_of)),
        }
    };
    bands.into_iter().map(ring).collect()
}

/// The dashes along a line, unless they are too many.
fn dashed(line: &Round, style: BorderStyle, width: f64) -> Option<RingShape> {
    let (dash, gap) = match style {
        BorderStyle::Dotted => (width, width),
        _ if width < 3.0 => (width * 3.0, width * 2.0),
        _ => (width * 2.0, width),
    };
    let length = line.length();
    let count = (length / (dash + gap)).round().max(1.0);
    let period = length / count;
    let is_round = style == BorderStyle::Dotted && width > 1.0;
    let dash = if is_round { 0.0 } else { dash.min(period) };
    (count <= MAX_DASHES).then(|| RingShape::Line {
        path: line.path(),
        width,
        lengths: (dash, period - dash),
        count,
    })
}

fn bands_of(side: &Side, is_first: bool) -> [Option<Band>; 2] {
    let dark = darker(side.color);
    let shaded = |is_dark: bool| if is_dark { dark } else { side.color };
    let part = |of: f64| (side.width / of).round() / side.width;
    let band = |from: f64, to: f64, color: Color| Band {
        from,
        to,
        color,
        dashes: None,
    };
    let (first, second) = match side.style {
        BorderStyle::None | BorderStyle::Hidden => return [None, None],
        BorderStyle::Double if side.width >= 3.0 => (
            band(0.0, part(3.0), side.color),
            Some(band(1.0 - part(3.0), 1.0, side.color)),
        ),
        BorderStyle::Solid | BorderStyle::Double => (band(0.0, 1.0, side.color), None),
        BorderStyle::Inset => (band(0.0, 1.0, shaded(is_first)), None),
        BorderStyle::Outset => (band(0.0, 1.0, shaded(!is_first)), None),
        BorderStyle::Groove | BorderStyle::Ridge => {
            let is_dark = is_first == (side.style == BorderStyle::Groove);
            (
                band(0.0, part(2.0), shaded(is_dark)),
                Some(band(part(2.0), 1.0, shaded(!is_dark))),
            )
        }
        BorderStyle::Dashed | BorderStyle::Dotted => {
            let dashes = Some((side.style, side.width));
            let whole = band(0.0, 1.0, side.color);
            (Band { dashes, ..whole }, None)
        }
    };
    [Some(first), second]
}

/// The areas of some sides. All four together are the whole box: each ends at the lines from
/// the corners through those of the inside, which go on until two of them meet.
fn wedges(rect: Rect, [top, right, bottom, left]: [f64; 4], is_of: [bool; 4]) -> Path {
    let reach = |length: f64, both: f64| if both > 0.0 { length / both } else { 1e9 };
    let far = reach(rect.width(), left + right).min(reach(rect.height(), top + bottom));
    let Rect { x0, y0, x1, y1 } = rect;
    let outer = [
        Point::new(x0, y0),
        Point::new(x1, y0),
        Point::new(x1, y1),
        Point::new(x0, y1),
    ];
    let inner = [
        Point::new(x0 + left * far, y0 + top * far),
        Point::new(x1 - right * far, y0 + top * far),
        Point::new(x1 - right * far, y1 - bottom * far),
        Point::new(x0 + left * far, y1 - bottom * far),
    ];
    let mut path = PathBuilder::new();
    let corners = outer.into_iter().zip(inner);
    let next = corners.clone().cycle().skip(1);
    for ((from, to), _) in corners.zip(next).zip(is_of).filter(|(_, is)| *is) {
        path.move_to(from.0);
        for point in [to.0, to.1, from.1] {
            path.line_to(point);
        }
        path.close();
    }
    path.build()
}
