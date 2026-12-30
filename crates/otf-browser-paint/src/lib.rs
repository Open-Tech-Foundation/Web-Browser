//! Draws a page that is laid out.
//!
//! [`paint`] takes the boxes and the fragments of a layout, and gives a scene of 2D-Engine
//! with what is seen in a [`View`]: backgrounds, borders and text, in the order of CSS. It
//! says where nothing goes, asks the layout nothing, and does no I/O. Making pixels is left
//! to whoever has the scene.
//!
//! Edges of boxes go to whole pixels of the screen, so that they are sharp, and what touches
//! in the layout touches on the screen.

#![forbid(unsafe_code)]

mod border;
mod color;
mod order;

use std::collections::HashSet;
use std::fmt;

use otf_2d_engine_color::{BlendMode, BlendSpace, Color as Drawn};
use otf_2d_engine_geom::{Affine, PathBuilder, Point as Place, Rect};
use otf_2d_engine_scene::{
    Cap, Dash, EncodeError, FillRule, FontIdentity, FontRef, Glyph, Paint, Scene, SceneBuilder,
    StrokeStyle, TextRun,
};
use otf_browser_layout::{BoxId, BoxTree, Fragment, Length};
use otf_browser_style::Computed;
use otf_browser_style::values::{Color, Visibility};

use border::{Dashes, Side};
use color::drawn;
use order::{Area, Part, border_area, is_hidden_cell};

/// The most shapes, letters and dashes of one scene.
pub const MAX_PARTS: usize = 4_000_000;

/// The part of a page to draw.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Its left edge, in CSS pixels.
    pub x: Length,
    /// Its top.
    pub y: Length,
    /// Its width, in pixels of the screen.
    pub width: u32,
    /// Its height, in pixels of the screen.
    pub height: u32,
    /// How many pixels of the screen a CSS pixel is wide.
    pub scale: f64,
}

/// A font for some text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// What the scene calls it.
    pub font: FontRef,
    /// Which font that is.
    pub identity: FontIdentity,
    /// How large the text is, in CSS pixels.
    pub size: f32,
}

/// What is drawn.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    /// The boxes of the layout.
    pub boxes: &'a BoxTree,
    /// Where they are.
    pub page: &'a Fragment,
    /// The box whose background is that of the whole page.
    pub canvas: Option<BoxId>,
    /// The font of a style that has a number in the text of the layout.
    pub fonts: &'a dyn Fn(&Computed, u32) -> Option<Face>,
}

impl fmt::Debug for Source<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Source")
            .field("page", &self.page)
            .finish_non_exhaustive()
    }
}

/// Why a page is not drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum PaintError {
    /// It has more than [`MAX_PARTS`].
    TooMany,
    /// 2D-Engine does not take a part of it.
    Refused(EncodeError),
}

impl fmt::Display for PaintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooMany => f.write_str("the page has too much to draw"),
            Self::Refused(error) => write!(f, "the page cannot be drawn: {error}"),
        }
    }
}

impl std::error::Error for PaintError {}

impl From<EncodeError> for PaintError {
    fn from(error: EncodeError) -> Self {
        Self::Refused(error)
    }
}

/// Draws what is seen of a page.
///
/// # Errors
///
/// [`PaintError`].
pub fn paint(source: &Source<'_>, view: &View) -> Result<Scene, PaintError> {
    let mut scene = Scene::default();
    paint_into(SceneBuilder::new(&mut scene), source, view)?;
    Ok(scene)
}

fn paint_into(
    mut builder: SceneBuilder<'_>,
    source: &Source<'_>,
    view: &View,
) -> Result<(), PaintError> {
    // As in all browsers, colours are mixed as they are stored.
    builder.set_blend_space(BlendSpace::Srgb)?;
    let (width, height) = (f64::from(view.width), f64::from(view.height));
    let mut painter = Painter {
        source,
        scale: view.scale,
        left: (view.x.to_px() * view.scale).round(),
        top: (view.y.to_px() * view.scale).round(),
        view: Rect::new(0.0, 0.0, width, height),
        builder,
        clip: None,
        known: HashSet::new(),
        count: 0,
    };
    painter.fill(painter.view, Drawn::from_srgb8(255, 255, 255, 255))?;
    if let Some(canvas) = source.canvas.and_then(|id| source.boxes.get(id)) {
        let style = &canvas.style;
        painter.fill(
            painter.view,
            drawn(&style.paint.background_color, &style.text.color),
        )?;
    }
    // All of the page; what is not seen of it is left out below.
    let all = Area {
        left: -Length::MAX,
        top: -Length::MAX,
        right: Length::MAX,
        bottom: Length::MAX,
    };
    for part in order::in_order(source.boxes, source.page, all) {
        painter.part(&part)?;
    }
    painter.clip_to(None)?;
    painter.builder.finish()?;
    Ok(())
}

struct Painter<'a, 's> {
    source: &'a Source<'a>,
    scale: f64,
    /// Where the view begins, in pixels of the screen.
    left: f64,
    top: f64,
    view: Rect,
    builder: SceneBuilder<'s>,
    /// What cuts the shapes that are drawn now.
    clip: Option<Rect>,
    /// The fonts that the scene knows.
    known: HashSet<FontRef>,
    count: usize,
}

impl Painter<'_, '_> {
    fn x(&self, x: Length) -> f64 {
        x.to_px() * self.scale - self.left
    }

    fn y(&self, y: Length) -> f64 {
        y.to_px() * self.scale - self.top
    }

    /// An area on the screen, with its edges on whole pixels.
    fn rect(&self, area: Area) -> Rect {
        let (x0, y0) = (self.x(area.left).round(), self.y(area.top).round());
        let (x1, y1) = (self.x(area.right).round(), self.y(area.bottom).round());
        Rect::new(x0, y0, x1.max(x0), y1.max(y0))
    }

    fn charge(&mut self, parts: usize) -> Result<(), PaintError> {
        self.count = self.count.saturating_add(parts);
        if self.count > MAX_PARTS {
            Err(PaintError::TooMany)
        } else {
            Ok(())
        }
    }

    fn part(&mut self, part: &Part<'_>) -> Result<(), PaintError> {
        let style = &part.source.style;
        if style.text.visibility != Visibility::Visible {
            return Ok(());
        }
        let clip = self.rect(part.clip).intersect(self.view);
        if clip.is_empty() {
            return Ok(());
        }
        if part.fragment.text.is_some() {
            return self.text(part, clip);
        }
        if let Some(cell) = part.cell {
            let color = drawn(&style.paint.background_color, &style.text.color);
            let area = self.rect(cell).intersect(clip);
            return if area.is_empty() {
                Ok(())
            } else {
                self.fill(area, color)
            };
        }
        if is_hidden_cell(part.fragment, part.source) {
            return Ok(());
        }
        let outer = self.rect(border_area(part.fragment, part.at));
        let seen = outer.intersect(clip);
        if seen.is_empty() {
            return Ok(());
        }
        if self.source.canvas != Some(part.fragment.source) {
            self.fill(
                seen,
                drawn(&style.paint.background_color, &style.text.color),
            )?;
        }
        self.border(part, outer, clip)
    }

    fn fill(&mut self, rect: Rect, color: Drawn) -> Result<(), PaintError> {
        if color.is_transparent() {
            return Ok(());
        }
        self.charge(1)?;
        self.clip_to(None)?;
        let path = PathBuilder::new().rect(rect).build();
        let paint = Paint::Solid(color.into());
        self.builder
            .fill(FillRule::NonZero, Affine::IDENTITY, &paint, &path)?;
        Ok(())
    }

    /// Cuts what is drawn from now on. Layers are never inside each other, however many boxes
    /// are.
    fn clip_to(&mut self, clip: Option<Rect>) -> Result<(), PaintError> {
        if clip == self.clip {
            return Ok(());
        }
        if self.clip.take().is_some() {
            self.builder.pop_layer()?;
        }
        if let Some(rect) = clip {
            self.charge(1)?;
            let path = PathBuilder::new().rect(rect).build();
            self.builder
                .push_layer(BlendMode::SrcOver, 1.0, Affine::IDENTITY, Some(&path))?;
            self.clip = clip;
        }
        Ok(())
    }

    /// Cuts something if it is not all within `clip`. Being outside of the view cuts nothing.
    fn clip_for(&mut self, bounds: Rect, clip: Rect) -> Result<(), PaintError> {
        let is_whole = clip.contains_rect(bounds.intersect(self.view));
        self.clip_to((!is_whole).then_some(clip))
    }

    fn border(&mut self, part: &Part<'_>, outer: Rect, clip: Rect) -> Result<(), PaintError> {
        let (lines, widths) = (&part.source.style.border, &part.fragment.border);
        let current = &part.source.style.text.color;
        let side = |width: Length, style, color| Side {
            width: (width.to_px() * self.scale).round(),
            style,
            color: drawn(color, current),
        };
        let sides = [
            side(widths.top, lines.top_style, &lines.top_color),
            side(widths.right, lines.right_style, &lines.right_color),
            side(widths.bottom, lines.bottom_style, &lines.bottom_color),
            side(widths.left, lines.left_style, &lines.left_color),
        ];
        if sides.iter().all(|side| side.width <= 0.0) {
            return Ok(());
        }
        let shapes = border::shapes(outer, &sides, self.view);
        if shapes.fills.is_empty() && shapes.dashes.is_empty() {
            return Ok(());
        }
        self.clip_for(outer, clip)?;
        for (color, path) in &shapes.fills {
            self.charge(1)?;
            let paint = Paint::Solid((*color).into());
            self.builder
                .fill(FillRule::NonZero, Affine::IDENTITY, &paint, path)?;
        }
        for dashes in &shapes.dashes {
            self.dashes(dashes)?;
        }
        Ok(())
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a cast of a float stops at the ends of the range"
    )]
    fn dashes(&mut self, dashes: &Dashes) -> Result<(), PaintError> {
        let Dashes {
            from,
            to,
            width,
            lengths: (dash, gap),
            color,
        } = *dashes;
        let length = (to.x - from.x).max(to.y - from.y);
        self.charge((length / (dash + gap)).ceil() as usize)?;
        let cap = if dash == 0.0 { Cap::Round } else { Cap::Butt };
        let style = StrokeStyle {
            width: width as f32,
            start_cap: cap,
            end_cap: cap,
            dash: Some(Dash::new(&[dash as f32, gap as f32], 0.0)),
            ..StrokeStyle::default()
        };
        let mut path = PathBuilder::new();
        path.move_to(from).line_to(to);
        let paint = Paint::Solid(color.into());
        self.builder
            .stroke(&style, Affine::IDENTITY, &paint, &path.build())?;
        Ok(())
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "2D-Engine takes such numbers"
    )]
    fn text(&mut self, part: &Part<'_>, clip: Rect) -> Result<(), PaintError> {
        let Some(run) = &part.fragment.text else {
            return Ok(());
        };
        let style = &part.source.style;
        let color = drawn(&style.text.color, &Color::BLACK);
        let Some(face) = (self.source.fonts)(style, run.font) else {
            return Ok(());
        };
        if color.is_transparent() || run.glyphs.is_empty() {
            return Ok(());
        }
        // Letters can stick out of their room, but not by much more than their size.
        let around = f64::from(face.size) * 2.0 * self.scale;
        let bounds = self
            .rect(border_area(part.fragment, part.at))
            .inflate(around);
        if bounds.intersect(clip).is_empty() {
            return Ok(());
        }
        self.charge(run.glyphs.len())?;
        self.clip_for(bounds, clip)?;
        if self.known.insert(face.font) {
            self.builder.add_font(face.font, face.identity)?;
        }
        // The line that the letters stand on is on a whole pixel, as the boxes are.
        let baseline = self.y(part.at.y + run.baseline).round();
        let at = Place::new(self.x(part.at.x), baseline);
        let glyphs: Vec<Glyph> = run
            .glyphs
            .iter()
            .map(|glyph| {
                let x = glyph.x.to_px() * self.scale;
                let y = (glyph.y - run.baseline).to_px() * self.scale;
                Glyph::new(glyph.id, x as f32, y as f32)
            })
            .collect();
        let paint = Paint::Solid(color.into());
        let size = (f64::from(face.size) * self.scale) as f32;
        let mut drawn = TextRun::new(face.font, size, &paint, &glyphs);
        drawn.transform = Affine::translate(at.to_vec2());
        self.builder.draw_text_run(&drawn)?;
        Ok(())
    }
}
