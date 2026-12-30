//! Where background images are.

use otf_2d_engine_geom::Rect;
use otf_browser_style::values::{AutoLength, BackgroundRepeat, BackgroundSize, Edge, Tile};

/// The images across or down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Axis {
    /// Where the first one is.
    pub start: f64,
    pub size: f64,
    /// How far it is to the next, if there is one.
    pub step: Option<f64>,
}

impl Axis {
    /// The numbers of the images that are seen between two places, and how many they are.
    pub(crate) fn seen(&self, from: f64, to: f64) -> (f64, f64) {
        match self.step {
            None => (0.0, 1.0),
            Some(step) => {
                let first = ((from - self.start - self.size) / step).floor() + 1.0;
                let end = ((to - self.start) / step).ceil();
                (first, (end - first).max(0.0))
            }
        }
    }
}

/// The images in an area, which their places and sizes are of. There are none if they have no
/// size.
pub(crate) fn tiles(
    area: Rect,
    size: &BackgroundSize,
    (x, y): (&Edge, &Edge),
    repeat: BackgroundRepeat,
    scale: f64,
) -> Option<[Axis; 2]> {
    // A gradient is as large as it can be if nothing else is said, so these mean the same.
    let (width, height) = match size {
        BackgroundSize::Of(width, height) => (width, height),
        BackgroundSize::Cover | BackgroundSize::Contain => (&AutoLength::Auto, &AutoLength::Auto),
    };
    let across = axis(area.x0, area.width(), width, x, repeat.0, scale)?;
    let down = axis(area.y0, area.height(), height, y, repeat.1, scale)?;
    Some([across, down])
}

fn axis(
    from: f64,
    length: f64,
    size: &AutoLength,
    place: &Edge,
    repeat: Tile,
    scale: f64,
) -> Option<Axis> {
    let mut size = match size {
        AutoLength::Auto => length,
        AutoLength::Length(size) => {
            let size = size.resolve(length / scale) * scale;
            // On whole pixels, but never gone.
            if size > 0.0 {
                size.round().max(1.0)
            } else {
                0.0
            }
        }
    };
    if size <= 0.0 {
        return None;
    }
    if repeat == Tile::Round {
        size = length / (length / size).round().max(1.0);
    }
    let offset = (place.resolve((length - size) / scale) * scale).round();
    let fits = (length / size + 1e-9).floor();
    Some(match repeat {
        Tile::Space if fits >= 2.0 => Axis {
            start: from,
            size,
            step: Some(size + (length - fits * size) / (fits - 1.0)),
        },
        Tile::Space | Tile::None => Axis {
            start: from + offset,
            size,
            step: None,
        },
        Tile::Repeat | Tile::Round => Axis {
            start: from + offset,
            size,
            step: Some(size),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use otf_browser_style::values::LengthPercentage;

    #[test]
    fn images_are_repeated_as_the_standard_says() {
        let at = |repeat| {
            let size = AutoLength::Length(LengthPercentage::pixels(30.0));
            axis(10.0, 100.0, &size, &Edge::START, repeat, 1.0)
        };
        let of = |start, size, step| Some(Axis { start, size, step });
        assert_eq!(at(Tile::None), of(10.0, 30.0, None));
        assert_eq!(at(Tile::Repeat), of(10.0, 30.0, Some(30.0)));
        assert_eq!(at(Tile::Space), of(10.0, 30.0, Some(35.0)));
        let third = 100.0 / 3.0;
        assert_eq!(at(Tile::Round), of(10.0, third, Some(third)));
    }

    #[test]
    fn only_images_that_are_seen_count() {
        let axis = Axis {
            start: 0.0,
            size: 10.0,
            step: Some(20.0),
        };
        assert_eq!(axis.seen(0.0, 100.0), (0.0, 5.0));
        assert_eq!(axis.seen(10.0, 20.0), (1.0, 0.0));
        assert_eq!(axis.seen(-5.0, 5.0), (0.0, 1.0));
        assert_eq!(axis.seen(9.0, 21.0), (0.0, 2.0));
    }
}
