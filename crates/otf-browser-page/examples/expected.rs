//! Tells where the elements of a page are that say where they should be, for
//! `scripts/check-layout.py`.
//!
//! Each line of the input is a word and what goes with it in hexadecimal:
//!
//! - `font` with a name and a file,
//! - `page` with HTML,
//! - `check` with selectors, as in `checkLayout()` of Web Platform Tests. For each element
//!   that they match, a line of output has what is measured of it, of its parent and of all
//!   that is in it, as `attribute expected measured`, with `;` between them. Before that
//!   and a `|` is what they use that we do not have.
//!
//! An empty line follows the answer to each `check`. If the page cannot be laid out, the
//! answer is a line that begins with `error`.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap};
use std::error::Error;
use std::io::{BufWriter, Write, stdin, stdout};
use std::sync::Arc;

use otf_browser_css::{Context, Contrast, Device, FontSizes, SelectorList, Units};
use otf_browser_dom::{Document, NodeId};
use otf_browser_layout::{Fragment, Layout, Length, Natural, Point, Sides, Size, Source, Special};
use otf_browser_page::{Fonts, parse_document, scrolls_window, special, style_all};
use otf_browser_style::values::Position;
use otf_browser_style::{Page, PageState, Property, Rules, Style, StyleSheet};

type Failure = Box<dyn Error>;

fn main() -> Result<(), Failure> {
    let mut out = BufWriter::new(stdout().lock());
    let mut fonts = Fonts::bundled();
    let mut page = Err("no page".into());
    for line in stdin().lines() {
        let line = line?;
        let mut words = line.split(' ');
        let word = words.next().unwrap_or_default();
        let mut next = || bytes(words.next().unwrap_or_default());
        match word {
            "font" => {
                let name = String::from_utf8(next()?)?;
                if !fonts.add(&name, &next()?) {
                    return Err("no font".into());
                }
            }
            "page" => page = Laid::new(&String::from_utf8(next()?)?, &fonts),
            _ => {
                match &page {
                    Ok(page) => page.check(&String::from_utf8(next()?)?, &mut out)?,
                    Err(error) => writeln!(out, "error {error}")?,
                }
                writeln!(out)?;
            }
        }
    }
    Ok(out.flush()?)
}

fn bytes(hex: &str) -> Result<Vec<u8>, Failure> {
    let pairs = hex.as_bytes().chunks(2);
    let bytes = pairs.map(|pair| u8::from_str_radix(&String::from_utf8_lossy(pair), 16));
    Ok(bytes.collect::<Result<_, _>>()?)
}

/// The box of an element.
#[derive(Clone, Copy)]
struct Measured {
    /// The corner of its first part.
    at: Point,
    /// The corners of all of them together.
    start: Point,
    end: Point,
    border: Sides,
    padding: Sides,
    margin: Sides,
    /// The size of what can be scrolled to.
    inside: Size,
}

struct Laid {
    document: Document,
    styles: HashMap<NodeId, Style>,
    boxes: HashMap<NodeId, Measured>,
}

impl Laid {
    fn new(html: &str, fonts: &Fonts) -> Result<Self, Failure> {
        let document = parse_document(html)?;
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
            has_scripts: true,
        };
        let mut css = String::new();
        for (node, _) in document.descendants(document.root()) {
            let is_style = document.element(node).is_some_and(|e| e.is_html("style"));
            for text in document.children(node).filter(|_| is_style) {
                if let Some(otf_browser_dom::NodeData::Text(text)) = document.data(text) {
                    css.push_str(text);
                    css.push('\n');
                }
            }
        }
        let sheets = [
            StyleSheet::user_agent(),
            StyleSheet::new(&css, otf_browser_style::Origin::Author),
        ];
        let rules = Rules::new(&sheets, &device);
        let styles = style_all(
            &document,
            &PageState::default(),
            &rules,
            fonts,
            1_000_000_000,
        )?;
        let source = Source {
            document: &document,
            style: &|node| styles.get(&node),
            scrolls_window: scrolls_window(&document, |node| styles.get(&node)),
            special: &|node| replaced(&document, node).or_else(|| special(&document, node)),
        };
        let mut layout = Layout::new(&source)?;
        let window = Size {
            width: Length::from_px(800.0),
            height: Length::from_px(600.0),
        };
        let fragment = layout.run(window, fonts, 100_000_000)?;
        let boxes = measure(&layout, &fragment);
        Ok(Self {
            document,
            styles,
            boxes,
        })
    }

    fn check(&self, selectors: &str, out: &mut impl Write) -> Result<(), Failure> {
        let source = otf_browser_css::Source::new(selectors);
        let list = SelectorList::parse(&source.values()).ok_or("not a selector")?;
        let state = PageState::default();
        let page = Page::new(&self.document, &state);
        let mut context = Context::new(100_000_000);
        for (node, _) in self.document.descendants(self.document.root()) {
            let Some(element) = page.element(node) else {
                continue;
            };
            if !list.iter().any(|s| s.matches(element, &mut context)) {
                continue;
            }
            let inside = self.document.descendants(node).map(|(node, _)| node);
            let parent = self.document.parent(node);
            let mut found = Vec::new();
            let mut used = BTreeSet::new();
            for around in std::iter::successors(parent, |node| self.document.parent(*node)) {
                self.missing(around, &mut used);
            }
            for node in parent.into_iter().chain([node]).chain(inside) {
                self.expectations(node, &mut found);
                self.missing(node, &mut used);
            }
            if !found.is_empty() {
                let used = used.into_iter().collect::<Vec<_>>();
                writeln!(out, "{}|{}", used.join(","), found.join(";"))?;
            }
        }
        Ok(())
    }

    /// Notes what an element uses that we do not have.
    fn missing(&self, node: NodeId, used: &mut BTreeSet<&'static str>) {
        let (Some(element), Some(style)) = (self.document.element(node), self.styles.get(&node))
        else {
            return;
        };
        // The script copies the property to this one, which any style can have.
        let mode = style.custom.get("--writing-mode");
        if mode.is_some_and(|mode| mode.values().text().trim() != "horizontal-tb") {
            used.insert("vertical writing");
        }
        let display = style.computed.show(Property::Display);
        if display.contains("grid") {
            used.insert("grid");
        } else if display.contains("table") {
            used.insert("tables");
        }
        match &*element.name {
            "button" | "input" | "select" | "textarea" | "fieldset" | "meter" | "progress" => {
                used.insert("forms");
            }
            "svg" | "video" | "iframe" | "object" | "embed" | "audio" => {
                used.insert("svg, video or frames");
            }
            _ => {}
        }
    }

    fn expectations(&self, node: NodeId, found: &mut Vec<String>) {
        let Some(element) = self.document.element(node) else {
            return;
        };
        for attribute in &element.attributes {
            let name = attribute.name.strip_prefix("data-");
            let value = name.and_then(|name| Some((name, self.measured(node, name)?)));
            if let Some((name, measured)) = value.filter(|_| !attribute.value.is_empty()) {
                found.push(format!("{name} {} {measured}", attribute.value.trim()));
            }
        }
    }

    /// What a script would get, if there is such a thing to expect.
    fn measured(&self, node: NodeId, name: &str) -> Option<String> {
        if name == "expected-display" {
            let style = self.styles.get(&node)?;
            return Some(style.computed.show(Property::Display));
        }
        let Some(found) = self.boxes.get(&node) else {
            let is_known = name.starts_with("expected-")
                || name.starts_with("offset-")
                || name.starts_with("total-");
            return is_known.then(|| "0".to_owned());
        };
        let (width, height) = (found.end.x - found.start.x, found.end.y - found.start.y);
        let from = self.offsets_from(node);
        let (Measured { border, .. }, across, down) = (
            found,
            width - found.border.across(),
            height - found.border.down(),
        );
        let (left, top) = (found.at.x - from.x, found.at.y - from.y);
        // Scripts get whole numbers for most of it.
        let whole = |length: Length| Some((length.to_px() + 0.5).floor());
        let exact = |length: Length| Some(length.to_px());
        let value = match name {
            "expected-width" => whole(width),
            "expected-height" => whole(height),
            "offset-x" => whole(left),
            "offset-y" => whole(top),
            "expected-client-width" => whole(across),
            "expected-client-height" => whole(down),
            "expected-scroll-width" => whole(found.inside.width),
            "expected-scroll-height" => whole(found.inside.height),
            "expected-bounding-client-rect-width" => exact(width),
            "expected-bounding-client-rect-height" => exact(height),
            "total-x" => whole(border.left).zip(whole(left)).map(|(a, b)| a + b),
            "total-y" => whole(border.top).zip(whole(top)).map(|(a, b)| a + b),
            "expected-padding-top" => exact(found.padding.top),
            "expected-padding-right" => exact(found.padding.right),
            "expected-padding-bottom" => exact(found.padding.bottom),
            "expected-padding-left" => exact(found.padding.left),
            "expected-margin-top" => exact(found.margin.top),
            "expected-margin-right" => exact(found.margin.right),
            "expected-margin-bottom" => exact(found.margin.bottom),
            "expected-margin-left" => exact(found.margin.left),
            _ => None,
        };
        value.map(|value| value.to_string())
    }

    /// Where `offsetLeft` and `offsetTop` count from: CSSOM View §7.
    fn offsets_from(&self, node: NodeId) -> Point {
        let is_static = |node: NodeId| {
            let style = self.styles.get(&node);
            style.is_none_or(|style| style.computed.boxes.position == Position::Static)
        };
        let mut around = self.document.parent(node);
        while let Some(node_around) = around {
            let element = self.document.element(node_around);
            let is = |name| element.is_some_and(|element| element.is_html(name));
            if is("body") && is_static(node_around) {
                break;
            }
            let is_cell = is("td") || is("th") || is("table");
            if (!is_static(node_around) || is_cell && is_static(node))
                && let Some(found) = self.boxes.get(&node_around)
            {
                return Point {
                    x: found.at.x + found.border.left,
                    y: found.at.y + found.border.top,
                };
            }
            around = self.document.parent(node_around);
        }
        Point::default()
    }
}

/// Images have the size that `scripts/check-layout.py` read from their files.
fn replaced(document: &Document, node: NodeId) -> Option<Special> {
    let element = document.element(node)?;
    let number = |text: &str| text.parse::<f64>().ok();
    let (width, height) = if element.is_html("img") {
        let size = element.attribute("natural-size").unwrap_or("0 0");
        let (width, height) = size.split_once(' ')?;
        (number(width)?, number(height)?)
    } else if element.is_html("canvas") {
        let size = |name, default| element.attribute(name).and_then(number).unwrap_or(default);
        (size("width", 300.0), size("height", 150.0))
    } else {
        return None;
    };
    Some(Special::Replaced(Natural {
        width: Some(width),
        height: Some(height),
        ratio: (width > 0.0 && height > 0.0).then_some(width / height),
    }))
}

fn measure(layout: &Layout, page: &Arc<Fragment>) -> HashMap<NodeId, Measured> {
    let mut found: HashMap<NodeId, Measured> = HashMap::new();
    let mut rest = vec![(Point::default(), Sides::default(), page)];
    while let Some((at, margin, fragment)) = rest.pop() {
        for child in fragment.children.iter().rev() {
            let at = Point {
                x: at.x + child.at.x,
                y: at.y + child.at.y,
            };
            rest.push((at, child.margin, &child.fragment));
        }
        let Some(source) = layout.boxes().get(fragment.source) else {
            continue;
        };
        // Text has the element that it is in as its box in the tree.
        let Some(node) = source.node.filter(|_| fragment.text.is_none()) else {
            continue;
        };
        let Fragment {
            size,
            border,
            padding,
            reach,
            ..
        } = &**fragment;
        let end = Point {
            x: at.x + size.width,
            y: at.y + size.height,
        };
        let (at_right, at_bottom) = source.begins();
        let inside = Size {
            width: size.width - border.across() + if at_right { reach.left } else { reach.right },
            height: size.height - border.down() + if at_bottom { reach.top } else { reach.bottom },
        };
        let all = found.entry(node).or_insert(Measured {
            at,
            start: at,
            end,
            border: *border,
            padding: *padding,
            margin,
            inside,
        });
        all.start.x = all.start.x.min(at.x);
        all.start.y = all.start.y.min(at.y);
        all.end.x = all.end.x.max(end.x);
        all.end.y = all.end.y.max(end.y);
    }
    found
}
