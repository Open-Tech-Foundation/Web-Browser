//! A page that is open: the document, and what is known of it so far.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use otf_2d_engine_cpu::{CpuRenderer, PixelFormat, Pixmap, RenderParams};
use otf_2d_engine_scene::Scene;
use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_dom::{Document, NodeData, NodeId};
use otf_browser_layout::{BoxId, Fragment, Layout, Length, Size, Source};
use otf_browser_paint::{View, paint};
use otf_browser_style::{Origin, PageState, Rules, Style, StyleSheet};
use otf_fonts_core::Font;

use crate::{
    Fonts, LAYOUT_WORK, STYLE_WORK, canvas, parse_document, scrolls_window, special, style_all,
};

/// Why there is no picture of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PageError {
    /// The document reached a limit.
    Document(otf_browser_html::LimitReached),
    /// Its styles did.
    Style(otf_browser_style::LimitReached),
    /// Its boxes did.
    Layout(otf_browser_layout::LimitReached),
    /// There is too much to draw.
    Paint(String),
}

impl fmt::Display for PageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document(e) => write!(f, "the document is too large: {e}"),
            Self::Style(e) => write!(f, "the styles are too much work: {e}"),
            Self::Layout(e) => write!(f, "the page is too much work: {e}"),
            Self::Paint(e) => write!(f, "the page cannot be drawn: {e}"),
        }
    }
}

impl std::error::Error for PageError {}

/// What of a page is to be seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageView {
    /// How far it is scrolled to the right, in CSS pixels.
    pub x: f64,
    /// How far down.
    pub y: f64,
    /// The width, in pixels of the screen.
    pub width: u32,
    /// The height, in pixels of the screen.
    pub height: u32,
    /// How many pixels of the screen a CSS pixel is wide.
    pub scale: f64,
}

impl PageView {
    /// The width and height of the window, in CSS pixels.
    fn window(&self) -> (f64, f64) {
        (
            f64::from(self.width) / self.scale,
            f64::from(self.height) / self.scale,
        )
    }

    fn is_same_size(&self, other: &Self) -> bool {
        (self.width, self.height) == (other.width, other.height)
            && self.scale.to_bits() == other.scale.to_bits()
    }
}

/// A page, from its HTML to what is drawn. It keeps what it has worked out, so that
/// scrolling does no layout.
#[derive(Debug)]
pub struct OpenPage {
    document: Document,
    /// What is in its `<style>` elements.
    css: String,
    fonts: Fonts,
    placed: Option<Placed>,
}

#[derive(Debug)]
struct Placed {
    /// It is for a window of this size.
    view: PageView,
    layout: Layout,
    page: Arc<Fragment>,
    canvas: Option<BoxId>,
}

impl OpenPage {
    /// Reads a page.
    ///
    /// # Errors
    ///
    /// [`PageError::Document`].
    pub fn new(html: &str, fonts: Fonts) -> Result<Self, PageError> {
        let document = parse_document(html).map_err(PageError::Document)?;
        let css = css(&document);
        Ok(Self {
            document,
            css,
            fonts,
            placed: None,
        })
    }

    /// What is drawn for a view, and how far the page can be scrolled to the right and down,
    /// in CSS pixels. Styles and layout are only worked out for a new size.
    ///
    /// # Errors
    ///
    /// [`PageError`].
    pub fn scene(&mut self, view: &PageView) -> Result<(Scene, (f64, f64)), PageError> {
        let placed = match self.placed.take() {
            Some(placed) if placed.view.is_same_size(view) => placed,
            _ => self.place(view)?,
        };
        let source = otf_browser_paint::Source {
            boxes: placed.layout.boxes(),
            page: &placed.page,
            canvas: placed.canvas,
            fonts: &|style, number| self.fonts.face(style, number),
        };
        let scene = paint(
            &source,
            &View {
                x: Length::from_px(view.x),
                y: Length::from_px(view.y),
                width: view.width,
                height: view.height,
                scale: view.scale,
            },
        )
        .map_err(|e| PageError::Paint(e.to_string()))?;
        let reach = placed.page.reach;
        let reach = (reach.right.to_px().max(0.0), reach.bottom.to_px().max(0.0));
        self.placed = Some(placed);
        Ok((scene, reach))
    }

    fn place(&self, view: &PageView) -> Result<Placed, PageError> {
        let (width, height) = view.window();
        let font = FontSizes::assumed(16.0);
        let device = Device {
            units: Units {
                font,
                root_font: font,
                width,
                height,
            },
            pixel_ratio: view.scale,
            is_dark: false,
            reduces_motion: false,
            contrast: Contrast::Any,
            has_scripts: false,
        };
        let sheets = [
            StyleSheet::user_agent(),
            StyleSheet::new(&self.css, Origin::Author),
        ];
        let rules = Rules::new(&sheets, &device);
        let state = PageState::default();
        let document = &self.document;
        let styles: HashMap<NodeId, Style> =
            style_all(document, &state, &rules, &self.fonts, STYLE_WORK)
                .map_err(PageError::Style)?;
        let style = |node| styles.get(&node);
        let source = Source {
            document,
            style: &style,
            scrolls_window: scrolls_window(document, style),
            special: &|node| special(document, node),
        };
        let mut layout = Layout::new(&source).map_err(PageError::Layout)?;
        let window = Size {
            width: Length::from_px(width),
            height: Length::from_px(height),
        };
        let page = layout
            .run(window, &self.fonts, LAYOUT_WORK)
            .map_err(PageError::Layout)?;
        let canvas = canvas(document, style).and_then(|node| layout.boxes().of(node));
        Ok(Placed {
            view: *view,
            layout,
            page,
            canvas,
        })
    }
}

/// Makes pixels of scenes, with the fonts of a page. It has all that it needs, so that it can
/// be on another thread than the page.
#[derive(Debug)]
pub struct Drawing {
    fonts: Vec<Font>,
}

impl Drawing {
    /// Draws pages that have these fonts.
    #[must_use]
    pub fn new(fonts: &Fonts) -> Self {
        Self {
            fonts: fonts.files(),
        }
    }

    /// The pixels of a scene: four bytes for each, red, green, blue and alpha, from the top
    /// left.
    ///
    /// # Errors
    ///
    /// [`PageError::Paint`].
    pub fn draw(&self, scene: &Scene, view: &PageView) -> Result<Vec<u8>, PageError> {
        let mut params = RenderParams::new(view.width, view.height);
        params.fonts = Some(&self.fonts);
        let mut pixels = Pixmap::new(view.width, view.height, PixelFormat::Rgba8Premul);
        CpuRenderer::new()
            .render(scene, &mut pixels.as_target(), &params)
            .map_err(|e| PageError::Paint(format!("{e:?}")))?;
        Ok(pixels.data().to_vec())
    }
}

fn css(document: &Document) -> String {
    let mut css = String::new();
    for (node, _) in document.descendants(document.root()) {
        let around = document
            .parent(node)
            .and_then(|parent| document.element(parent));
        if let Some(NodeData::Text(text)) = document.data(node)
            && around.is_some_and(|element| element.is_html("style"))
        {
            css.push_str(text);
        }
    }
    css
}
