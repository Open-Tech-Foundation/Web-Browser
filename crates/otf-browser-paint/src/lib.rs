//! Draws a page that is laid out.
//!
//! [`paint`] takes the boxes and the fragments of a layout, and gives a scene of 2D-Engine
//! with what is seen in a [`View`]: shadows, backgrounds, borders and text, in the order of CSS. It
//! says where nothing goes, asks the layout nothing, and does no I/O. Making pixels is left
//! to whoever has the scene.
//!
//! Edges of boxes go to whole pixels of the screen, so that they are sharp, and what touches
//! in the layout touches on the screen.

#![forbid(unsafe_code)]

mod background;
mod border;
mod color;
mod corners;
mod gradient;
mod order;

use std::collections::HashSet;
use std::fmt;

use otf_2d_engine_color::{BlendMode, BlendSpace, Color as Drawn};
use otf_2d_engine_geom::{Affine, Path, PathBuilder, Point as Place, Rect, Vec2};
use otf_2d_engine_scene::{
    BoxShadow, Cap, Dash, EncodeError, FillRule, FontIdentity, FontRef, Glyph, Paint, Scene,
    SceneBuilder, StrokeStyle, TextRun, Tiling, TransformRef,
};
use otf_browser_layout::{BoxId, BoxTree, Fragment, Length, Sides};
use otf_browser_style::Computed;
use otf_browser_style::values::{
    Attachment, BackgroundBox, Color, Gradient, Image, Radius, Shadow, Visibility,
};

use border::{Dashes, Ring, RingShape, Side};
use color::drawn;
use corners::Round;
use gradient::Ready;
use order::{Area, Cut, Part, Step, border_area, has_corners, is_hidden_cell};

/// The most shapes, letters and dashes of one scene.
pub const MAX_PARTS: usize = 4_000_000;

/// How often one scene can cover all of the view, if everything has one plain colour. What has
/// an [effect](EFFECT) covers less.
pub const MAX_COVER: f64 = 5_000.0;

/// How much more work a pixel of a gradient, a shadow, something with an opacity or something
/// cut by round corners is than one of a plain colour, about.
pub const EFFECT: f64 = 50.0;

/// The most pixels of a background image that is drawn once and then copied. Larger ones are
/// never many.
const MAX_TILE: f64 = 1_000_000.0;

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
    /// It has more than [`MAX_PARTS`], or more than [`MAX_COVER`].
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
        clips: Vec::new(),
        cuts: Vec::new(),
        groups: Vec::new(),
        known: HashSet::new(),
        count: 0,
        covered: 0.0,
    };
    painter.fill(painter.view, Drawn::from_srgb8(255, 255, 255, 255))?;
    // All of the page; what is not seen of it is left out below.
    let all = Area {
        left: -Length::MAX,
        top: -Length::MAX,
        right: Length::MAX,
        bottom: Length::MAX,
    };
    let (steps, cuts) = order::in_order(source.boxes, source.page, all);
    painter.cuts = cuts.iter().map(|cut| painter.cut(cut)).collect();
    painter.canvas()?;
    for step in steps {
        match step {
            Step::Draw(part) => painter.part(&part)?,
            Step::Begin(opacity) => {
                painter.close_clips(0)?;
                painter.groups.push(Group {
                    opacity,
                    is_there: false,
                    bounds: None,
                });
            }
            Step::End => {
                painter.close_clips(0)?;
                if let Some(group) = painter.groups.pop().filter(|group| group.is_there) {
                    painter.builder.pop_layer()?;
                    painter.cover(group.bounds.unwrap_or(Rect::ZERO), EFFECT)?;
                }
            }
        }
    }
    painter.close_clips(0)?;
    painter.builder.finish()?;
    Ok(())
}

/// What is drawn as one.
struct Group {
    opacity: f64,
    is_there: bool,
    /// Where something of it is drawn.
    bounds: Option<Rect>,
}

struct Painter<'a, 's> {
    source: &'a Source<'a>,
    scale: f64,
    /// Where the view begins, in pixels of the screen.
    left: f64,
    top: f64,
    view: Rect,
    builder: SceneBuilder<'s>,
    /// What cuts the shapes that are drawn now, from the outside.
    clips: Vec<Round>,
    /// The boxes with round corners that cut what is in them, each with the number of the one
    /// around it.
    cuts: Vec<(Round, Option<usize>)>,
    /// What is drawn as one now, from the outside. The scene only gets those in which
    /// something is seen.
    groups: Vec<Group>,
    /// The fonts that the scene knows.
    known: HashSet<FontRef>,
    count: usize,
    /// How many pixels of a plain colour would be as much work as all so far.
    covered: f64,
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

    /// The border box of a part, with its round corners.
    fn round(&self, part: &Part<'_>) -> Round {
        let area = border_area(part.fragment, part.at);
        let rect = self.rect(area);
        if !has_corners(part.source) {
            return Round::square(rect);
        }
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let radius = |Radius(across, down): &Radius| {
            let of = |radius: f64| radius.max(0.0) * self.scale;
            (
                of(across.resolve(width.to_px())),
                of(down.resolve(height.to_px())),
            )
        };
        let border = &part.source.style.border;
        let corners = [
            &border.top_left,
            &border.top_right,
            &border.bottom_right,
            &border.bottom_left,
        ];
        Round::new(rect, corners.map(radius))
    }

    /// The widths of the borders in pixels of the screen, from the top.
    fn borders(&self, part: &Part<'_>) -> [f64; 4] {
        self.widths(&part.fragment.border)
    }

    fn widths(&self, sides: &Sides) -> [f64; 4] {
        [sides.top, sides.right, sides.bottom, sides.left]
            .map(|width| (width.to_px() * self.scale).round())
    }

    fn cut(&self, cut: &Cut<'_>) -> (Round, Option<usize>) {
        let round = self.round(&cut.part);
        (round.inset(self.borders(&cut.part)), cut.around)
    }

    /// The background of the root element, which is that of all there is to see.
    fn canvas(&mut self) -> Result<(), PaintError> {
        let Some(canvas) = self.source.canvas.and_then(|id| self.source.boxes.get(id)) else {
            return Ok(());
        };
        let root = self.source.page.children.first();
        let area = root.map_or(self.view, |root| {
            self.rect(border_area(&root.fragment, root.at))
        });
        let view = Round::square(self.view);
        self.color(&view, &canvas.style, &[])?;
        self.images(&canvas.style, &[], &|_| view, &|_| area)
    }

    /// Counts the pixels of something that is drawn.
    fn cover(&mut self, bounds: Rect, weight: f64) -> Result<(), PaintError> {
        let seen = bounds.intersect(self.view);
        if seen.is_empty() {
            return Ok(());
        }
        if let Some(group) = self.groups.last_mut() {
            group.bounds = Some(group.bounds.map_or(seen, |bounds| bounds.union(seen)));
        }
        self.covered += seen.area() * weight;
        if self.covered > self.view.area() * MAX_COVER {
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
        let outer = self.round(part);
        if let Some(cell) = part.cell {
            let cell = Round::square(self.rect(cell));
            let clips = self.clips_for(cell.rect, clip, part.round);
            self.color(&cell, style, &clips)?;
            return self.images(style, &clips, &|_| cell, &|_| outer.rect);
        }
        if is_hidden_cell(part.fragment, part.source) {
            return Ok(());
        }
        self.shadows(part, &outer, clip, false)?;
        if outer.rect.intersect(clip).is_empty() {
            return Ok(());
        }
        if self.source.canvas != Some(part.fragment.source) {
            self.background(part, &outer, clip)?;
        }
        self.shadows(part, &outer, clip, true)?;
        self.border(part, &outer, clip)
    }

    fn background(&mut self, part: &Part<'_>, outer: &Round, clip: Rect) -> Result<(), PaintError> {
        let style = &part.source.style;
        let inner = outer.inset(self.borders(part));
        let content = inner.inset(self.widths(&part.fragment.padding));
        let area = |which: BackgroundBox| match which {
            BackgroundBox::Border => *outer,
            BackgroundBox::Padding => inner,
            BackgroundBox::Content => content,
        };
        let clips = self.clips_for(outer.rect, clip, part.round);
        let paint = &style.paint;
        let last = paint.clips.cycle(paint.images.0.len().saturating_sub(1));
        self.color(&last.map_or(*outer, |last| area(*last)), style, &clips)?;
        self.images(style, &clips, &area, &|which| area(which).rect)
    }

    /// The background colour, in an area.
    fn color(&mut self, area: &Round, style: &Computed, clips: &[Round]) -> Result<(), PaintError> {
        let color = drawn(&style.paint.background_color, &style.text.color);
        if color.is_transparent() || area.rect.is_empty() {
            return Ok(());
        }
        // A rectangle can be cut without a layer.
        let (area, clips) = match clips {
            [clip, rest @ ..] if area.is_square() && clip.is_square() => {
                (Round::square(area.rect.intersect(clip.rect)), rest)
            }
            clips => (*area, clips),
        };
        if area.rect.is_empty() {
            return Ok(());
        }
        self.clip_to(clips)?;
        self.cover(area.rect, 1.0)?;
        self.shape(&Paint::Solid(color.into()), Affine::IDENTITY, &area.path())
    }

    fn shape(&mut self, paint: &Paint, transform: Affine, path: &Path) -> Result<(), PaintError> {
        self.charge(1)?;
        self.builder
            .fill(FillRule::NonZero, transform, paint, path)?;
        Ok(())
    }

    /// The background images, the last one first. `seen` is where they are seen, and `origin`
    /// what their places are of.
    fn images(
        &mut self,
        style: &Computed,
        clips: &[Round],
        seen: &dyn Fn(BackgroundBox) -> Round,
        origin: &dyn Fn(BackgroundBox) -> Rect,
    ) -> Result<(), PaintError> {
        let paint = &style.paint;
        for (index, image) in paint.images.0.iter().enumerate().rev() {
            let Image::Gradient(gradient) = image else {
                continue;
            };
            let all = (
                paint.sizes.cycle(index),
                paint.x.cycle(index),
                paint.y.cycle(index),
                paint.repeats.cycle(index),
                paint.origins.cycle(index),
                paint.clips.cycle(index),
            );
            let (Some(size), Some(x), Some(y), Some(repeat), Some(from), Some(clip)) = all else {
                continue;
            };
            let is_fixed = paint.attachments.cycle(index) == Some(&Attachment::Fixed);
            let area = if is_fixed { self.view } else { origin(*from) };
            let seen = seen(*clip);
            let Some(tiles) = background::tiles(area, size, (x, y), *repeat, self.scale) else {
                continue;
            };
            let mut clips = clips.to_vec();
            if !seen.is_square() {
                clips.push(seen);
            }
            let bounds = clips
                .iter()
                .fold(seen.rect.intersect(self.view), |bounds, clip| {
                    bounds.intersect(clip.rect)
                });
            if !bounds.is_empty() {
                self.clip_to(&clips)?;
                self.tiles(gradient, tiles, bounds, &style.text.color)?;
            }
        }
        Ok(())
    }

    /// Fills an area with a gradient, once or again and again.
    fn tiles(
        &mut self,
        gradient: &Gradient,
        [across, down]: [background::Axis; 2],
        area: Rect,
        current: &Color,
    ) -> Result<(), PaintError> {
        let (left, columns) = across.seen(area.x0, area.x1);
        let (top, rows) = down.seen(area.y0, area.y1);
        let tile = Rect::new(0.0, 0.0, across.size, down.size);
        let at = |column: f64, row: f64| {
            let x = across.start + column * across.step.unwrap_or(0.0);
            let y = down.start + row * down.step.unwrap_or(0.0);
            Vec2::new(x, y)
        };
        if columns * rows <= 64.0 || tile.width() * tile.height() > MAX_TILE {
            let mut row = 0.0;
            while row < rows {
                let mut column = 0.0;
                while column < columns {
                    let tile = tile.translate(at(left + column, top + row));
                    let seen = tile.intersect(area);
                    if !seen.is_empty() {
                        self.gradient(gradient, tile, seen, current)?;
                    }
                    column += 1.0;
                }
                row += 1.0;
            }
            return Ok(());
        }
        self.builder.push_pattern(&Tiling {
            x_step: across.step.unwrap_or(across.size),
            y_step: down.step.unwrap_or(down.size),
            ..Tiling::new(tile)
        })?;
        self.gradient(gradient, tile, tile, current)?;
        let pattern = self.builder.pop_pattern()?;
        // One that is there only once in a direction must not be seen again.
        let first = at(left, top);
        let once = |axis: &background::Axis, start: f64, (from, to): (f64, f64)| match axis.step {
            Some(_) => (from, to),
            None => (from.max(start), to.min(start + axis.size)),
        };
        let (x0, x1) = once(&across, first.x, (area.x0, area.x1));
        let (y0, y1) = once(&down, first.y, (area.y0, area.y1));
        if x0 >= x1 || y0 >= y1 {
            return Ok(());
        }
        self.cover(Rect::new(x0, y0, x1, y1), EFFECT)?;
        let transform: TransformRef = self.builder.intern_transform(Affine::translate(first))?;
        let paint = Paint::Pattern {
            pattern,
            transform,
            color: None,
        };
        let path = Round::square(Rect::new(x0, y0, x1, y1)).path();
        self.shape(&paint, Affine::IDENTITY, &path)
    }

    /// Fills the part of a rectangle that is seen with a gradient that is of all of it.
    fn gradient(
        &mut self,
        gradient: &Gradient,
        tile: Rect,
        seen: Rect,
        current: &Color,
    ) -> Result<(), PaintError> {
        self.charge(gradient.stops.len())?;
        self.cover(seen, EFFECT)?;
        let path = Round::square(seen).path();
        match gradient::ready(gradient, tile, self.scale, current) {
            Ready::Solid(color) => self.shape(&Paint::Solid(color.into()), Affine::IDENTITY, &path),
            Ready::Linear {
                from,
                to,
                stops,
                extend,
            } => {
                let paint = Paint::LinearGradient {
                    start: from,
                    end: to,
                    stops: self.builder.intern_stops(&stops)?,
                    extend,
                };
                self.shape(&paint, Affine::IDENTITY, &path)
            }
            Ready::Radial {
                center,
                radius,
                ratio,
                stops,
                extend,
            } => {
                let transform = gradient::stretch(center, ratio);
                let Some(back) = transform.inverse() else {
                    return Ok(());
                };
                let paint = Paint::RadialGradient {
                    center,
                    radius,
                    focal: None,
                    stops: self.builder.intern_stops(&stops)?,
                    extend,
                };
                self.shape(&paint, transform, &path.transformed(back))
            }
        }
    }

    /// The shadows of a box: those that fall out of it, or those that fall into it. The last
    /// is the lowest.
    fn shadows(
        &mut self,
        part: &Part<'_>,
        outer: &Round,
        clip: Rect,
        is_inset: bool,
    ) -> Result<(), PaintError> {
        let shadows = &part.source.style.paint.shadows.0;
        let current = &part.source.style.text.color;
        let is_wanted = |shadow: &&Shadow| shadow.is_inset == is_inset;
        for shadow in shadows.iter().rev().filter(is_wanted) {
            let color = drawn(&shadow.color, current);
            if color.is_transparent() {
                continue;
            }
            let area = if is_inset {
                outer.inset(self.borders(part))
            } else {
                *outer
            };
            let shadow = BoxShadow {
                offset: Vec2::new(shadow.x * self.scale, shadow.y * self.scale),
                blur: shadow.blur * self.scale,
                spread: shadow.spread * self.scale,
                inset: is_inset,
                ..BoxShadow::new(area.rect, area.circles())
            };
            let bounds = match shadow.render_sigma(Affine::IDENTITY) {
                Some(_) if is_inset => area.rect,
                Some(sigma) => shadow.extent(sigma),
                None => continue,
            };
            if bounds.intersect(clip).is_empty() {
                continue;
            }
            self.charge(1)?;
            let clips = self.clips_for(bounds, clip, part.round);
            self.clip_to(&clips)?;
            self.cover(bounds.intersect(clip), EFFECT)?;
            self.builder
                .box_shadow(&shadow, Affine::IDENTITY, color.into())?;
        }
        Ok(())
    }

    fn fill(&mut self, rect: Rect, color: Drawn) -> Result<(), PaintError> {
        let path = PathBuilder::new().rect(rect).build();
        self.shape(&Paint::Solid(color.into()), Affine::IDENTITY, &path)
    }

    /// Ends all that cuts, but for the first few.
    fn close_clips(&mut self, keep: usize) -> Result<(), PaintError> {
        while self.clips.len() > keep {
            self.clips.pop();
            self.builder.pop_layer()?;
        }
        Ok(())
    }

    /// Makes ready to draw: with what is drawn as one, and with just these clips, each within
    /// the one before.
    fn clip_to(&mut self, clips: &[Round]) -> Result<(), PaintError> {
        for Group {
            opacity, is_there, ..
        } in &mut self.groups
        {
            if !*is_there {
                #[allow(clippy::cast_possible_truncation, reason = "it is between 0 and 1")]
                let alpha = *opacity as f32;
                self.builder
                    .push_layer(BlendMode::SrcOver, alpha, Affine::IDENTITY, None)?;
                *is_there = true;
            }
        }
        let same = self.clips.iter().zip(clips).take_while(|(a, b)| a == b);
        let same = same.count();
        self.close_clips(same)?;
        for clip in clips.iter().skip(same) {
            self.charge(1)?;
            let weight = if clip.is_square() { 1.0 } else { EFFECT };
            self.cover(clip.rect, weight)?;
            self.builder.push_layer(
                BlendMode::SrcOver,
                1.0,
                Affine::IDENTITY,
                Some(&clip.path()),
            )?;
            self.clips.push(*clip);
        }
        Ok(())
    }

    /// What cuts something of these bounds. Being outside of the view cuts nothing.
    fn clips_for(&self, bounds: Rect, clip: Rect, mut round: Option<usize>) -> Vec<Round> {
        let seen = bounds.intersect(self.view);
        let mut clips = Vec::new();
        while let Some((cut, around)) = round.and_then(|round| self.cuts.get(round)) {
            if !cut.contains(seen.intersect(clip)) {
                clips.push(*cut);
            }
            round = *around;
        }
        if !clip.contains_rect(seen) {
            clips.push(Round::square(clip));
        }
        clips.reverse();
        clips
    }

    fn border(&mut self, part: &Part<'_>, outer: &Round, clip: Rect) -> Result<(), PaintError> {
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
        let clips = self.clips_for(outer.rect, clip, part.round);
        self.cover(outer.rect.intersect(clip), 1.0)?;
        if !outer.is_square() {
            for ring in border::rings(outer, &sides) {
                self.ring(&ring, &clips)?;
            }
            return Ok(());
        }
        let shapes = border::shapes(outer.rect, &sides, self.view);
        if shapes.fills.is_empty() && shapes.dashes.is_empty() {
            return Ok(());
        }
        self.clip_to(&clips)?;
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
    fn ring(&mut self, ring: &Ring, clips: &[Round]) -> Result<(), PaintError> {
        self.clip_to(clips)?;
        self.charge(1)?;
        if let Some(within) = &ring.within {
            self.builder
                .push_layer(BlendMode::SrcOver, 1.0, Affine::IDENTITY, Some(within))?;
        }
        let paint = Paint::Solid(ring.color.into());
        match &ring.shape {
            RingShape::Fill(path) => {
                self.builder
                    .fill(FillRule::EvenOdd, Affine::IDENTITY, &paint, path)?;
            }
            RingShape::Line {
                path,
                width,
                lengths,
                count,
            } => {
                self.charge(*count as usize)?;
                let style = dash_style(*width, *lengths);
                self.builder
                    .stroke(&style, Affine::IDENTITY, &paint, path)?;
            }
        }
        if ring.within.is_some() {
            self.builder.pop_layer()?;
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
        let style = dash_style(width, (dash, gap));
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
        let clips = self.clips_for(bounds, clip, part.round);
        self.clip_to(&clips)?;
        self.cover(bounds.intersect(clip), 1.0)?;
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

#[allow(
    clippy::cast_possible_truncation,
    reason = "2D-Engine takes such numbers"
)]
fn dash_style(width: f64, (dash, gap): (f64, f64)) -> StrokeStyle {
    let cap = if dash == 0.0 { Cap::Round } else { Cap::Butt };
    StrokeStyle {
        width: width as f32,
        start_cap: cap,
        end_cap: cap,
        dash: Some(Dash::new(&[dash as f32, gap as f32], 0.0)),
        ..StrokeStyle::default()
    }
}
