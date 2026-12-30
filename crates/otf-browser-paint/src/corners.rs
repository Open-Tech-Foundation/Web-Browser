//! Boxes with round corners.

use otf_2d_engine_geom::{Path, PathBuilder, Point, Rect, RectRadii};

/// How far the control points of a quarter of an ellipse are along its sides.
const HANDLE: f64 = 0.552_284_749_830_793_4;

/// A box whose corners may be round, in pixels of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Round {
    pub rect: Rect,
    /// How far each corner is rounded, across and down: the top left, the top right, the
    /// bottom right and the bottom left one.
    pub radii: [(f64, f64); 4],
}

impl Round {
    pub(crate) fn square(rect: Rect) -> Self {
        Self {
            rect,
            radii: [(0.0, 0.0); 4],
        }
    }

    /// If two corners together are longer than a side, all are made smaller alike.
    pub(crate) fn new(rect: Rect, radii: [(f64, f64); 4]) -> Self {
        let [a, b, c, d] = radii;
        let (width, height) = (rect.width(), rect.height());
        let factor = [
            (a.0 + b.0, width),
            (d.0 + c.0, width),
            (a.1 + d.1, height),
            (b.1 + c.1, height),
        ]
        .into_iter()
        .filter(|(both, side)| both > side)
        .map(|(both, side)| side / both)
        .fold(1.0, f64::min);
        Self {
            rect,
            radii: radii.map(|(across, down)| {
                // One that goes only one way is none.
                if across > 0.0 && down > 0.0 {
                    (across * factor, down * factor)
                } else {
                    (0.0, 0.0)
                }
            }),
        }
    }

    pub(crate) fn is_square(&self) -> bool {
        self.radii.iter().all(|radius| *radius == (0.0, 0.0))
    }

    /// What is left within borders of these widths: the top, right, bottom and left one.
    pub(crate) fn inset(&self, [top, right, bottom, left]: [f64; 4]) -> Self {
        let Rect { x0, y0, x1, y1 } = self.rect;
        let (x0, y0) = (x0 + left, y0 + top);
        let rect = Rect::new(x0, y0, (x1 - right).max(x0), (y1 - bottom).max(y0));
        let [a, b, c, d] = self.radii;
        let less = |(across, down): (f64, f64), x: f64, y: f64| {
            let (across, down) = (across - x, down - y);
            if across > 0.0 && down > 0.0 {
                (across, down)
            } else {
                (0.0, 0.0)
            }
        };
        let radii = [
            less(a, left, top),
            less(b, right, top),
            less(c, right, bottom),
            less(d, left, bottom),
        ];
        Self { rect, radii }
    }

    /// Whether all of this is in it, also at the corners.
    pub(crate) fn contains(&self, other: Rect) -> bool {
        if !self.rect.contains_rect(other) {
            return false;
        }
        let Rect { x0, y0, x1, y1 } = self.rect;
        let [a, b, c, d] = self.radii;
        // How far a corner of the other one is beyond the middle of the rounding.
        let is_in = |(across, down): (f64, f64), x: f64, y: f64| {
            let (x, y) = (across - x, down - y);
            x <= 0.0 || y <= 0.0 || (x / across).powi(2) + (y / down).powi(2) <= 1.0
        };
        is_in(a, other.x0 - x0, other.y0 - y0)
            && is_in(b, x1 - other.x1, other.y0 - y0)
            && is_in(c, x1 - other.x1, y1 - other.y1)
            && is_in(d, other.x0 - x0, y1 - other.y1)
    }

    pub(crate) fn path(&self) -> Path {
        let mut path = PathBuilder::new();
        self.add_to(&mut path);
        path.build()
    }

    pub(crate) fn add_to(&self, path: &mut PathBuilder) {
        let [a, b, c, d] = self.radii;
        if self.radii.iter().all(|(across, down)| across == down) {
            path.rounded_rect(self.rect, RectRadii::new(a.0, b.0, c.0, d.0));
            return;
        }
        let Rect { x0, y0, x1, y1 } = self.rect;
        let rest = 1.0 - HANDLE;
        path.move_to(Point::new(x0 + a.0, y0));
        path.line_to(Point::new(x1 - b.0, y0));
        path.curve_to(
            Point::new(x1 - b.0 * rest, y0),
            Point::new(x1, y0 + b.1 * rest),
            Point::new(x1, y0 + b.1),
        );
        path.line_to(Point::new(x1, y1 - c.1));
        path.curve_to(
            Point::new(x1, y1 - c.1 * rest),
            Point::new(x1 - c.0 * rest, y1),
            Point::new(x1 - c.0, y1),
        );
        path.line_to(Point::new(x0 + d.0, y1));
        path.curve_to(
            Point::new(x0 + d.0 * rest, y1),
            Point::new(x0, y1 - d.1 * rest),
            Point::new(x0, y1 - d.1),
        );
        path.line_to(Point::new(x0, y0 + a.1));
        path.curve_to(
            Point::new(x0, y0 + a.1 * rest),
            Point::new(x0 + a.0 * rest, y0),
            Point::new(x0 + a.0, y0),
        );
        path.close();
    }

    /// The length of its edge, closely enough for dashes.
    pub(crate) fn length(&self) -> f64 {
        let corners: f64 = self
            .radii
            .iter()
            .map(|(a, b)| {
                // Ramanujan's length of an ellipse, for a quarter, less the sides it is for.
                let quarter = std::f64::consts::FRAC_PI_4
                    * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt());
                quarter - a - b
            })
            .sum();
        2.0 * (self.rect.width() + self.rect.height()) + corners
    }

    /// The radii for shadows, which 2D-Engine takes only as parts of circles.
    pub(crate) fn circles(&self) -> RectRadii {
        let [a, b, c, d] = self.radii.map(|(across, down)| across.min(down));
        RectRadii::new(a, b, c, d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_are_made_smaller_alike() {
        let rect = Rect::new(0.0, 0.0, 100.0, 50.0);
        let round = Round::new(rect, [(100.0, 100.0), (0.0, 0.0), (0.0, 9.0), (20.0, 20.0)]);
        let a = 50.0 / 120.0;
        assert_eq!(round.radii[0], (100.0 * a, 100.0 * a));
        assert_eq!(round.radii[2], (0.0, 0.0));
        assert_eq!(round.radii[3], (20.0 * a, 20.0 * a));
    }

    #[test]
    fn what_is_in_a_corner_is_not_in_the_box() {
        let round = Round::new(Rect::new(0.0, 0.0, 100.0, 100.0), [(50.0, 50.0); 4]);
        assert!(round.contains(Rect::new(20.0, 20.0, 80.0, 80.0)));
        assert!(!round.contains(Rect::new(5.0, 5.0, 20.0, 20.0)));
        assert!(round.contains(Rect::new(0.0, 50.0, 100.0, 50.0)));
        assert!(!round.contains(Rect::new(0.0, 50.0, 101.0, 50.0)));
        let around = std::f64::consts::PI * 100.0;
        assert!((round.length() - around).abs() < 0.01);
        assert!(round.inset([50.0; 4]).is_square());
    }
}
