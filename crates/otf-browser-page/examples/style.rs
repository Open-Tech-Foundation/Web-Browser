//! Tells what the style of an element is, for `scripts/check-cascade.py` and
//! `scripts/check-values.py`.
//!
//! Each line of the input is a width, a height, a property, and then a selector and
//! a page in hexadecimal. Each line of the output is the computed value on the first
//! element that matches, or `initial` for a custom property that has none. For a
//! shorthand it is the values of all its properties, with `|` between them. `?` is for a
//! property that we do not know.

#![forbid(unsafe_code)]

use std::error::Error;
use std::io::{BufWriter, Write, stdin, stdout};

use otf_browser_css::{Context, Contrast, Device, FontSizes, SelectorList, Source, Units};
use otf_browser_dom::{Document, NodeData, NodeId};
use otf_browser_page::{STYLE_WORK, parse_document};
use otf_browser_style::{Cascade, Origin, Page, PageState, Property, Rules, Style, StyleSheet};

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(stdout().lock());
    for line in stdin().lines() {
        let line = line?;
        let words: Vec<&str> = line.split(' ').collect();
        let [width, height, property, selector, html] = words[..] else {
            return Err("a word is missing".into());
        };
        let font = FontSizes::assumed(16.0);
        let device = Device {
            units: Units {
                font,
                root_font: font,
                width: width.parse()?,
                height: height.parse()?,
            },
            pixel_ratio: 1.0,
            is_dark: false,
            reduces_motion: false,
            contrast: Contrast::Any,
            has_scripts: true,
        };
        let value = value(&device, property, &text(selector)?, &text(html)?)?;
        writeln!(out, "{}", value.replace('\n', " "))?;
    }
    Ok(out.flush()?)
}

fn text(hex: &str) -> Result<String, Box<dyn Error>> {
    let bytes: Result<Vec<u8>, _> = hex
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(&String::from_utf8_lossy(pair), 16))
        .collect();
    Ok(String::from_utf8(bytes?)?)
}

fn value(
    device: &Device,
    property: &str,
    selector: &str,
    html: &str,
) -> Result<String, Box<dyn Error>> {
    let properties = Property::all_of(property);
    if !property.starts_with("--") && properties.is_empty() {
        return Ok("?".to_owned());
    }
    let document = parse_document(html)?;
    let sheets: Vec<StyleSheet> = style_elements(&document)
        .iter()
        .map(|css| StyleSheet::new(css, Origin::Author))
        .collect();
    let rules = Rules::new(&sheets, device);
    let state = PageState::default();
    let page = Page::new(&document, &state);
    let source = Source::new(selector);
    let list = SelectorList::parse(&source.values()).ok_or("not a selector")?;
    let mut context = Context::new(1_000_000);
    let node = document
        .descendants(document.root())
        .map(|(node, _)| node)
        .find(|node| {
            page.element(*node)
                .is_some_and(|e| list.matches(e, &mut context))
        })
        .ok_or("nothing matches")?;

    // From the root down to the element.
    let mut path: Vec<NodeId> =
        std::iter::successors(Some(node), |node| document.parent(*node)).collect();
    path.reverse();
    let mut cascade = Cascade::new(&rules, STYLE_WORK);
    let mut style: Option<Style> = None;
    for element in path.into_iter().filter_map(|node| page.element(node)) {
        style = Some(cascade.style(element, style.as_ref())?);
    }
    let style = style.ok_or("no element")?;
    if property.starts_with("--") {
        return Ok(match style.custom.get(property) {
            Some(value) => value.values().text().to_owned(),
            None => "initial".to_owned(),
        });
    }
    let values = properties.into_iter().map(|p| style.computed.show(p));
    Ok(values.collect::<Vec<_>>().join(" | "))
}

/// What is in each `<style>`.
fn style_elements(document: &Document) -> Vec<String> {
    let nodes = document.descendants(document.root()).map(|(node, _)| node);
    nodes
        .filter(|node| document.element(*node).is_some_and(|e| e.name == "style"))
        .map(|node| {
            let texts = document
                .children(node)
                .filter_map(|child| match document.data(child) {
                    Some(NodeData::Text(text)) => Some(text.as_str()),
                    _ => None,
                });
            texts.collect()
        })
        .collect()
}
