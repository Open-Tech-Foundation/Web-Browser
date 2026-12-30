//! Gradients of CSS as those of 2D-Engine.

use otf_2d_engine_color::Color as Drawn;
use otf_2d_engine_geom::{Affine, Point, Rect};
use otf_2d_engine_scene::{ColorStop, Extend};
use otf_browser_style::values::{Color, Ending, Extent, Gradient, GradientShape, Stop};

use crate::color::{drawn, mix};

/// How a gradient is drawn in a rectangle.
#[derive(Debug, PartialEq)]
pub(crate) enum Ready {
    /// All of it has one colour.
    Solid(Drawn),
    Linear {
        from: Point,
        to: Point,
        stops: Vec<ColorStop>,
        extend: Extend,
    },
    Radial {
        center: Point,
        radius: f64,
        /// How much higher than wide it is.
        ratio: f64,
        stops: Vec<ColorStop>,
        extend: Extend,
    },
}

/// The number of parts in which a change that is not even is drawn.
const PARTS: u8 = 16;

/// A gradient for a rectangle in pixels of the screen, of which there are `scale` in one of
/// CSS.
pub(crate) fn ready(gradient: &Gradient, rect: Rect, scale: f64, current: &Color) -> Ready {
    match &gradient.shape {
        GradientShape::Linear(angle) => {
            let (sin, cos) = angle.to_radians().sin_cos();
            linear(gradient, rect, scale, (sin, -cos), current)
        }
        GradientShape::Towards(across, down) => {
            let (x, y) = (f64::from(*across), f64::from(*down));
            // The middle colour goes through the other two corners.
            let (x, y) = if x != 0.0 && y != 0.0 {
                (x * rect.height(), y * rect.width())
            } else {
                (x, y)
            };
            let length = x.hypot(y).max(f64::MIN_POSITIVE);
            linear(gradient, rect, scale, (x / length, y / length), current)
        }
        GradientShape::Radial(ending, x, y) => {
            let (width, height) = (rect.width(), rect.height());
            let x = x.resolve(width / scale) * scale;
            let y = y.resolve(height / scale) * scale;
            let radii = radii(ending, (x, y), (width, height), scale);
            let center = Point::new(rect.x0 + x, rect.y0 + y);
            radial(gradient, center, radii, scale, current)
        }
    }
}

fn linear(
    gradient: &Gradient,
    rect: Rect,
    scale: f64,
    (x, y): (f64, f64),
    current: &Color,
) -> Ready {
    // It is so long that the corners have just the first and the last colour.
    let length = (rect.width() * x).abs() + (rect.height() * y).abs();
    let stops = placed(&gradient.stops, length, scale, current);
    let (Some(first), Some(last)) = (stops.first().copied(), stops.last().copied()) else {
        return Ready::Solid(Drawn::TRANSPARENT);
    };
    let (mut start, mut end) = (first.0, last.0);
    let mut stops = stops;
    if (end - start) * length < 0.001 {
        if gradient.repeats || stops.len() < 2 {
            return Ready::Solid(last.1);
        }
        // From the first to the last colour at once.
        let half = 0.0005 / length.max(0.001);
        (start, end) = (start - half, end + half);
        stops = vec![(start, first.1), (end, last.1)];
    }
    let middle = rect.center();
    let point = |at: f64| {
        let along = (at - 0.5) * length;
        Point::new(middle.x + x * along, middle.y + y * along)
    };
    for stop in &mut stops {
        stop.0 = (stop.0 - start) / (end - start);
    }
    Ready::Linear {
        from: point(start),
        to: point(end),
        stops: engine(&stops),
        extend: extend(gradient),
    }
}

fn radial(
    gradient: &Gradient,
    center: Point,
    (across, down): (f64, f64),
    scale: f64,
    current: &Color,
) -> Ready {
    let mut stops = placed(&gradient.stops, across, scale, current);
    let (Some(first), Some(last)) = (stops.first().copied(), stops.last().copied()) else {
        return Ready::Solid(Drawn::TRANSPARENT);
    };
    if across < 0.001 || down < 0.001 {
        return Ready::Solid(last.1);
    }
    // 2D-Engine begins in the middle, where this may be within the colours already.
    let (from, length) = if gradient.repeats {
        (first.0, last.0 - first.0)
    } else {
        (0.0, last.0)
    };
    if length * across < 0.001 {
        return Ready::Solid(last.1);
    }
    for stop in &mut stops {
        stop.0 = (stop.0 - from) / length;
    }
    if gradient.repeats {
        let phase = (from / length).rem_euclid(1.0);
        let round = |by: f64| {
            stops
                .iter()
                .map(move |(at, color)| (at + phase - by, *color))
        };
        stops = round(1.0).chain(round(0.0)).collect();
    }
    Ready::Radial {
        center,
        radius: across * length,
        ratio: down / across,
        stops: engine(&cut(&stops)),
        extend: extend(gradient),
    }
}

fn extend(gradient: &Gradient) -> Extend {
    if gradient.repeats {
        Extend::Repeat
    } else {
        Extend::Pad
    }
}

/// The transform for a radial gradient, which makes a circle an ellipse about its middle.
pub(crate) fn stretch(center: Point, ratio: f64) -> Affine {
    // The middle must stay where it is.
    Affine::new([1.0, 0.0, 0.0, ratio, 0.0, center.y * (1.0 - ratio)])
}

/// What is between 0 and 1, with the colours that are at the ends.
fn cut(stops: &[(f64, Drawn)]) -> Vec<(f64, Drawn)> {
    let mut result = Vec::new();
    for edge in [0.0, 1.0] {
        let after = stops.partition_point(|(at, _)| *at <= edge);
        let before = after.checked_sub(1).and_then(|before| stops.get(before));
        let color = match (before, stops.get(after)) {
            (Some(before), Some(after)) => {
                let t = (edge - before.0) / (after.0 - before.0);
                mix(before.1, after.1, t)
            }
            (Some(one), None) | (None, Some(one)) => one.1,
            (None, None) => continue,
        };
        if edge == 0.0 {
            result.push((edge, color));
            result.extend(stops.iter().filter(|(at, _)| *at > 0.0 && *at <= 1.0));
        } else if result.last().is_none_or(|(at, _)| *at < edge) {
            result.push((edge, color));
        }
    }
    result
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "2D-Engine takes such numbers"
)]
fn engine(stops: &[(f64, Drawn)]) -> Vec<ColorStop> {
    let stop = |(at, color): &(f64, Drawn)| ColorStop::new(*at as f32, *color);
    stops.iter().map(stop).collect()
}

/// The place of each colour, 1 being the end of the gradient, each no smaller than the one
/// before.
fn placed(stops: &[Stop], length: f64, scale: f64, current: &Color) -> Vec<(f64, Drawn)> {
    let last = stops.len().saturating_sub(1);
    let mut places: Vec<Option<f64>> = Vec::with_capacity(stops.len());
    let mut most = f64::NEG_INFINITY;
    for (index, stop) in stops.iter().enumerate() {
        let place = match &stop.at {
            Some(at) => Some(at.resolve(length / scale) * scale / length.max(0.001)),
            None if index == 0 => Some(0.0),
            None if index == last => Some(1.0),
            None => None,
        };
        let place = place.map(|place| place.max(most));
        most = place.unwrap_or(most);
        places.push(place);
    }
    // Those without a place share the room between the others.
    let mut known: Vec<(f64, Option<Drawn>)> = Vec::with_capacity(stops.len());
    let mut rest = places.iter().zip(stops).peekable();
    while let Some((place, stop)) = rest.next() {
        let color = |stop: &Stop| stop.color.map(|color| drawn(&color, current));
        let Some(start) = *place else {
            continue;
        };
        known.push((start, color(stop)));
        let mut between = Vec::new();
        while let Some((_, stop)) = rest.next_if(|(place, _)| place.is_none()) {
            between.push(color(stop));
        }
        let end = rest.peek().and_then(|(place, _)| **place).unwrap_or(start);
        let mut at = start;
        let mut left = f64::from(u32::try_from(between.len()).unwrap_or(u32::MAX)) + 1.0;
        for color in between {
            at += (end - at) / left;
            left -= 1.0;
            known.push((at, color));
        }
    }
    let mut result: Vec<(f64, Drawn)> = Vec::with_capacity(known.len());
    let mut middle = None;
    for (at, color) in known {
        let Some(color) = color else {
            middle = Some(at);
            continue;
        };
        if let (Some(middle), Some(before)) = (middle.take(), result.last().copied()) {
            uneven(&mut result, before, middle, (at, color));
        }
        result.push((at, color));
    }
    result
}

/// Adds what is between two colours, if half of the change is at `middle`.
fn uneven(result: &mut Vec<(f64, Drawn)>, from: (f64, Drawn), middle: f64, to: (f64, Drawn)) {
    let length = to.0 - from.0;
    let half = (middle - from.0) / length;
    if length <= 0.0 || half == 0.5 {
        return;
    }
    if half <= 0.0 {
        result.push((from.0, to.1));
    } else if half >= 1.0 {
        result.push((to.0, from.1));
    } else {
        for part in 1..PARTS {
            let at = f64::from(part) / f64::from(PARTS);
            let t = at.powf(0.5_f64.ln() / half.ln());
            result.push((from.0 + at * length, mix(from.1, to.1, t)));
        }
    }
}

/// How far it goes across and down, given its middle in a box of this size.
fn radii(
    ending: &Ending,
    (x, y): (f64, f64),
    (width, height): (f64, f64),
    scale: f64,
) -> (f64, f64) {
    let (left, right) = (x.abs(), (width - x).abs());
    let (up, down) = (y.abs(), (height - y).abs());
    let is_close = |extent: Extent| matches!(extent, Extent::ClosestSide | Extent::ClosestCorner);
    let sides = |extent| {
        if is_close(extent) {
            (left.min(right), up.min(down))
        } else {
            (left.max(right), up.max(down))
        }
    };
    let is_side = |extent| matches!(extent, Extent::ClosestSide | Extent::FarthestSide);
    match ending {
        Ending::Radius(radius) => (radius * scale, radius * scale),
        Ending::Radii(across, down) => {
            let of = |length: &otf_browser_style::values::LengthPercentage, side: f64| {
                (length.resolve(side / scale) * scale).max(0.0)
            };
            (of(across, width), of(down, height))
        }
        Ending::Circle(extent) => {
            let (across, down) = sides(*extent);
            let radius = match extent {
                Extent::ClosestSide => across.min(down),
                Extent::FarthestSide => across.max(down),
                Extent::ClosestCorner | Extent::FarthestCorner => across.hypot(down),
            };
            (radius, radius)
        }
        Ending::Ellipse(extent) => {
            let (across, down) = sides(*extent);
            if is_side(*extent) {
                (across, down)
            } else {
                // As flat as the one that ends at the sides, but through the corner.
                let root = std::f64::consts::SQRT_2;
                (across * root, down * root)
            }
        }
    }
}
