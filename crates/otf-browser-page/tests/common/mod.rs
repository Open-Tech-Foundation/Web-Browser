//! Lays out pages for tests.

#![allow(dead_code, reason = "each test uses some of it")]
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "for tests"
)]

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_dom::{Document, NodeData, NodeId};
use otf_browser_layout::{
    BoxTree, Fragment, Layout, Length, LimitReached, Natural, Size, Source, Special,
};
use otf_browser_page::{Fonts, parse_document, scrolls_window, special, style_all};
use otf_browser_style::{Origin, PageState, Rules, Style, StyleSheet};

/// The size of the window.
pub fn window() -> Size {
    Size {
        width: Length::from_px(800.0),
        height: Length::from_px(600.0),
    }
}

/// The fonts that come with the browser, the one for mathematics also as `Sums`.
pub fn fonts() -> &'static Fonts {
    static FONTS: LazyLock<Fonts> = LazyLock::new(|| {
        let mut fonts = Fonts::bundled();
        let mut files = otf_fonts_bundled::FONTS.iter();
        let math = files.find(|font| font.family == "Noto Sans Math");
        assert!(fonts.add("Sums", math.expect("a font").data));
        assert!(!fonts.add("None", b"not a font"));
        fonts
    });
    &FONTS
}

/// The styles of a page, those in its `<style>` elements included.
pub fn styles(document: &Document) -> HashMap<NodeId, Style> {
    let font = FontSizes::assumed(16.0);
    let device = Device {
        units: Units {
            font,
            root_font: font,
            width: 800.0,
            height: 600.0,
        },
        pixel_ratio: 1.0,
        is_dark: false,
        reduces_motion: false,
        contrast: Contrast::Any,
        has_scripts: false,
    };
    let mut css = String::new();
    for (node, _) in document.descendants(document.root()) {
        let parent = document
            .parent(node)
            .and_then(|parent| document.element(parent));
        if let Some(NodeData::Text(text)) = document.data(node)
            && parent.is_some_and(|parent| parent.is_html("style"))
        {
            css.push_str(text);
        }
    }
    let sheets = [
        StyleSheet::user_agent(),
        StyleSheet::new(&css, Origin::Author),
    ];
    let rules = Rules::new(&sheets, &device);
    style_all(
        document,
        &PageState::default(),
        &rules,
        fonts(),
        1_000_000_000,
    )
    .expect("within the budget")
}

/// An image has the size in its `data-size`, `-` being none.
pub fn special_in_test(document: &Document, node: NodeId) -> Option<Special> {
    let element = document.element(node)?;
    if element.is_html("img") {
        let size = element.attribute("data-size").unwrap_or("0 0");
        let mut sizes = size.split(' ').map(|size| size.parse::<f64>().ok());
        let (width, height) = (sizes.next().flatten(), sizes.next().flatten());
        let ratio = width.zip(height).map(|(width, height)| width / height);
        return Some(Special::Replaced(Natural {
            width,
            height,
            ratio,
        }));
    }
    special(document, node)
}

/// A page and where its boxes are.
pub struct Laid {
    pub document: Document,
    pub layout: Layout,
    pub fragment: Arc<Fragment>,
}

pub fn lay_out(html: &str, work: u64) -> Result<Laid, LimitReached> {
    lay_out_document(parse_document(html).expect("a page"), work)
}

pub fn lay_out_document(document: Document, work: u64) -> Result<Laid, LimitReached> {
    let styles = styles(&document);
    let source = Source {
        document: &document,
        style: &|node| styles.get(&node),
        scrolls_window: scrolls_window(&document, |node| styles.get(&node)),
        special: &|node| special_in_test(&document, node),
    };
    let mut layout = Layout::new(&source)?;
    let fragment = layout.run(window(), fonts(), work)?;
    Ok(Laid {
        document,
        layout,
        fragment,
    })
}

impl Laid {
    pub fn new(html: &str) -> Self {
        lay_out(html, 1_000_000).expect("within the budget")
    }

    /// The fragment of an element, by ID or name, and where it is in the page.
    fn find(&self, id: &str) -> (f64, f64, Arc<Fragment>) {
        let mut rest = vec![(0.0, 0.0, Arc::clone(&self.fragment))];
        while let Some((x, y, fragment)) = rest.pop() {
            let node = self
                .layout
                .boxes()
                .get(fragment.source)
                .and_then(|b| b.node);
            if let Some(element) = node.and_then(|node| self.document.element(node))
                && (element.attribute("id") == Some(id) || element.name == id)
            {
                return (x, y, fragment);
            }
            for child in &fragment.children {
                let at = (x + child.at.x.to_px(), y + child.at.y.to_px());
                rest.push((at.0, at.1, Arc::clone(&child.fragment)));
            }
        }
        panic!("{id} has no box");
    }

    pub fn fragment_of(&self, id: &str) -> Arc<Fragment> {
        self.find(id).2
    }

    pub fn show(&self, id: &str) -> String {
        let (x, y, fragment) = self.find(id);
        let size = fragment.size;
        format!(
            "{id}: {x} {y} {} {}",
            size.width.to_px(),
            size.height.to_px()
        )
    }

    pub fn size(&self, id: &str) -> (f64, f64) {
        let size = self.find(id).2.size;
        (size.width.to_px(), size.height.to_px())
    }

    /// The names of the elements in one, and nothing for a box without an element.
    pub fn children(&self, id: &str) -> Vec<String> {
        let name = |fragment: &Fragment| {
            let node = self.layout.boxes().get(fragment.source)?.node?;
            Some(self.document.element(node)?.name.to_string())
        };
        let fragment = self.find(id).2;
        let names = fragment
            .children
            .iter()
            .map(|c| name(&c.fragment).unwrap_or_default());
        names.collect()
    }
}

/// Everything about a layout, without the names of boxes, which can differ.
pub fn describe(fragment: &Fragment, boxes: &BoxTree) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let mut rest: Vec<(usize, String, &Fragment)> = vec![(0, String::new(), fragment)];
    while let Some((depth, place, fragment)) = rest.pop() {
        let node = boxes.get(fragment.source).expect("a box that exists").node;
        let Fragment {
            size,
            border,
            padding,
            baselines,
            text,
            reach,
            ..
        } = fragment;
        let _ = writeln!(
            out,
            "{:depth$}{node:?} {place} {size:?} {border:?} {padding:?} {baselines:?} {reach:?} {text:?}",
            ""
        );
        for child in fragment.children.iter().rev() {
            let place = format!("{:?} {:?}", child.at, child.margin);
            rest.push((depth + 1, place, &child.fragment));
        }
    }
    out
}
