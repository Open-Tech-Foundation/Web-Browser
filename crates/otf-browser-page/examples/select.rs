//! Tells which elements selectors match, for `scripts/check-selectors.py`.
//!
//! Each line of the input is a word and something in hexadecimal: `page` and HTML,
//! `target` and the ID that the address points to, or `select` and selectors. Each
//! `select` gives a line of output: `invalid`, or the IDs of what they match.

#![forbid(unsafe_code)]

use std::error::Error;
use std::io::{BufWriter, Write, stdin, stdout};

use otf_browser_css::{Context, Element, SelectorList, Source};
use otf_browser_dom::Document;
use otf_browser_page::parse_document;
use otf_browser_style::{Page, PageState};

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(stdout().lock());
    let mut document = Document::new(0);
    let mut state = PageState::default();
    for line in stdin().lines() {
        let line = line?;
        let (word, hex) = line.split_once(' ').ok_or("a word is missing")?;
        let bytes: Result<Vec<u8>, _> = hex
            .as_bytes()
            .chunks(2)
            .map(|pair| u8::from_str_radix(&String::from_utf8_lossy(pair), 16))
            .collect();
        let text = String::from_utf8(bytes?)?;
        match word {
            "page" => document = parse_document(&text)?,
            "target" => {
                state.target = document
                    .descendants(document.root())
                    .map(|(node, _)| node)
                    .find(|n| document.element(*n).and_then(|e| e.attribute("id")) == Some(&text));
            }
            _ => writeln!(out, "{}", select(&document, &state, &text))?,
        }
    }
    Ok(out.flush()?)
}

fn select(document: &Document, state: &PageState, selectors: &str) -> String {
    let source = Source::new(selectors);
    let Some(list) = SelectorList::parse(&source.values()) else {
        return "invalid".to_owned();
    };
    let page = Page::new(document, state);
    let mut context = Context::new(10_000_000);
    let mut found = Vec::new();
    for (node, _) in document.descendants(document.root()) {
        if let Some(element) = page.element(node)
            && list
                .iter()
                .any(|s| s.pseudo_element().is_none() && s.matches(element, &mut context))
        {
            let id = document.element(node).and_then(|e| e.attribute("id"));
            found.push(id.unwrap_or(element.name()).to_owned());
        }
    }
    found.join(" ")
}
