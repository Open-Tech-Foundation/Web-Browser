//! Sizes, and the pixels of a window.

/// The largest width and height of a window, in pixels.
pub const MAX_SIDE: u32 = 16_384;

/// A width and a height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    /// From left to right.
    pub width: u32,
    /// From top to bottom.
    pub height: u32,
}

impl Size {
    /// How many pixels of the screen this is if one pixel of the window is `scale` 120ths
    /// of one: rounded half up, as Wayland asks.
    #[must_use]
    pub fn scaled(self, scale: u32) -> Self {
        let side = |side: u32| {
            let scaled = u64::from(side).saturating_mul(u64::from(scale));
            let scaled = scaled.saturating_add(60) / 120;
            u32::try_from(scaled).unwrap_or(MAX_SIDE).clamp(1, MAX_SIDE)
        };
        Self {
            width: side(self.width),
            height: side(self.height),
        }
    }

    fn row(self) -> usize {
        usize::try_from(self.width)
            .unwrap_or(usize::MAX)
            .saturating_mul(4)
    }

    /// The bytes of a picture of this size.
    #[must_use]
    pub fn bytes(self) -> usize {
        let rows = usize::try_from(self.height).unwrap_or(usize::MAX);
        self.row().saturating_mul(rows)
    }

    /// All of it.
    #[must_use]
    pub fn all(self) -> Area {
        Area {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        }
    }
}

/// A part of a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// Its left edge.
    pub x: u32,
    /// Its top edge.
    pub y: u32,
    /// Its width.
    pub width: u32,
    /// Its height.
    pub height: u32,
}

impl Area {
    /// The part of it that is in a picture, if there is one.
    #[must_use]
    pub fn inside(self, size: Size) -> Option<Self> {
        let width = self.width.min(size.width.checked_sub(self.x)?);
        let height = self.height.min(size.height.checked_sub(self.y)?);
        (width > 0 && height > 0).then_some(Self {
            width,
            height,
            ..self
        })
    }
}

/// A picture: rows from the top, each with four bytes for a pixel. They are red, green, blue
/// and alpha, and the colours are already multiplied by alpha.
#[derive(Clone, Copy, Debug)]
pub struct Pixels<'a> {
    size: Size,
    bytes: &'a [u8],
}

impl<'a> Pixels<'a> {
    /// There is none if the bytes are not as many as the size needs.
    #[must_use]
    pub fn new(size: Size, bytes: &'a [u8]) -> Option<Self> {
        (size.bytes() == bytes.len()).then_some(Self { size, bytes })
    }

    /// Its size.
    #[must_use]
    pub fn size(self) -> Size {
        self.size
    }

    /// Gives the bytes of an area as Wayland wants them, blue first, with where each piece
    /// belongs. A piece is a row, or all of the area if that is as wide as the picture.
    pub(crate) fn copy<E>(
        self,
        area: Area,
        mut write: impl FnMut(u64, &[u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        let Some(area) = area.inside(self.size) else {
            return Ok(());
        };
        let (row, part) = (self.size.row(), self.size_of(area));
        let (rows, length) = if part.width == self.size.width {
            (1, part.bytes())
        } else {
            (part.height, part.row())
        };
        let left = usize::try_from(area.x).unwrap_or(0).saturating_mul(4);
        let top = usize::try_from(area.y).unwrap_or(0).saturating_mul(row);
        let mut start = top.saturating_add(left);
        let mut out = Vec::with_capacity(length);
        for _ in 0..rows {
            let from = self.bytes.get(start..start.saturating_add(length));
            out.clear();
            let (pixels, _) = from.unwrap_or_default().as_chunks::<4>();
            out.extend(pixels.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]));
            write(u64::try_from(start).unwrap_or(u64::MAX), &out)?;
            start = start.saturating_add(row);
        }
        Ok(())
    }

    fn size_of(self, area: Area) -> Size {
        Size {
            width: area.width,
            height: area.height,
        }
    }
}

/// What has changed since a buffer was last written. Each buffer of a window is written less
/// often than the window changes, so it needs the changes of the others too.
#[derive(Clone, Debug, Default)]
pub(crate) struct Stale {
    areas: Vec<Area>,
}

/// More areas than this are put together to one.
const MAX_AREAS: usize = 32;

impl Stale {
    pub fn new(size: Size) -> Self {
        Self {
            areas: vec![size.all()],
        }
    }

    pub fn add(&mut self, changed: &[Area]) {
        for area in changed {
            if !self.areas.contains(area) {
                self.areas.push(*area);
            }
        }
        if self.areas.len() > MAX_AREAS {
            let all = self.areas.drain(..).reduce(|a, b| {
                let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                let end = |start: u32, length: u32| start.saturating_add(length);
                let right = end(a.x, a.width).max(end(b.x, b.width));
                let bottom = end(a.y, a.height).max(end(b.y, b.height));
                Area {
                    x,
                    y,
                    width: right.saturating_sub(x),
                    height: bottom.saturating_sub(y),
                }
            });
            self.areas.extend(all);
        }
    }

    /// Takes all, and leaves nothing.
    pub fn take(&mut self) -> Vec<Area> {
        std::mem::take(&mut self.areas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size {
        width: 3,
        height: 2,
    };

    fn area(x: u32, y: u32, width: u32, height: u32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn sizes_are_rounded_half_up() {
        let scaled = |side, scale| {
            Size {
                width: side,
                height: 1,
            }
            .scaled(scale)
            .width
        };
        assert_eq!(scaled(100, 120), 100);
        assert_eq!(scaled(100, 150), 125);
        assert_eq!(scaled(101, 180), 152); // 151.5
        assert_eq!(scaled(0, 120), 1);
        assert_eq!(scaled(u32::MAX, u32::MAX), MAX_SIDE);
    }

    #[test]
    fn pixels_must_fit_their_size() {
        assert!(Pixels::new(SIZE, &[0; 24]).is_some());
        assert!(Pixels::new(SIZE, &[0; 23]).is_none());
        let huge = Size {
            width: u32::MAX,
            height: u32::MAX,
        };
        assert!(Pixels::new(huge, &[]).is_none());
    }

    #[test]
    fn copies_only_the_area_with_blue_first() {
        let bytes: Vec<u8> = (0..24).collect();
        let pixels = Pixels::new(SIZE, &bytes).unwrap();
        let copy = |area| {
            let mut out = Vec::new();
            let write = |at, bytes: &[u8]| {
                out.push((at, bytes.to_vec()));
                Ok::<_, ()>(())
            };
            pixels.copy(area, write).unwrap();
            out
        };
        assert_eq!(
            copy(area(1, 0, 1, 2)),
            [(4, vec![6, 5, 4, 7]), (16, vec![18, 17, 16, 19])]
        );
        // As wide as the picture: in one piece.
        let whole = copy(SIZE.all());
        assert_eq!((whole.len(), whole[0].1.len()), (1, 24));
        // Cut to what there is.
        assert_eq!(copy(area(2, 1, 9, 9)), [(20, vec![22, 21, 20, 23])]);
        assert_eq!(copy(area(3, 0, 1, 1)), []);
        assert_eq!(copy(area(0, 9, 1, 1)), []);
    }

    #[test]
    fn a_buffer_gets_the_changes_that_it_missed() {
        let mut stale = Stale::new(SIZE);
        assert_eq!(stale.take(), [SIZE.all()]);
        stale.add(&[area(0, 0, 1, 1)]);
        stale.add(&[area(0, 0, 1, 1), area(2, 1, 1, 1)]);
        assert_eq!(stale.take(), [area(0, 0, 1, 1), area(2, 1, 1, 1)]);
        assert_eq!(stale.take(), []);
        // Many are put together, and none is lost.
        for x in 0..100 {
            stale.add(&[area(x, x, 2, 2)]);
        }
        let areas = stale.take();
        assert!(areas.len() <= MAX_AREAS);
        for x in 0..100 {
            let has = |a: &Area| {
                a.x <= x && a.y <= x && x + 2 <= a.x + a.width && x + 2 <= a.y + a.height
            };
            assert!(areas.iter().any(has), "{x}");
        }
    }
}
