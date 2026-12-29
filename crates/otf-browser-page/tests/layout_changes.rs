//! After changes, the layout is the same as one made from nothing.

#![forbid(unsafe_code)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "for tests"
)]

mod common;

use std::collections::HashMap;

use common::{describe, fonts, special_in_test, styles, window};
use otf_browser_dom::{Attribute, AttributeNamespace, Document, Element, NodeData, NodeId};
use otf_browser_layout::{Change, Layout, Source};
use otf_browser_page::{parse_document, scrolls_window};
use otf_browser_style::{Impact, Style};

/// Numbers that look random, and are the same in every run.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).unwrap_or(0) % end
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

const STYLES: &[&str] = &[
    "",
    "",
    "width:50%",
    "width:120px",
    "height:30px",
    "height:50%",
    "margin:10px 0",
    "margin:-5px auto 20px",
    "padding:5px",
    "padding-top:10%",
    "border:2px solid red",
    "color:red",
    "display:none",
    "display:contents",
    "display:inline",
    "display:inline-block",
    "display:flow-root",
    "display:block",
    "display:flex",
    "display:flex",
    "display:inline-flex;flex-wrap:wrap",
    "display:flex;flex-direction:column",
    "display:flex;flex-flow:column wrap-reverse;height:60px",
    "display:flex;align-items:baseline;justify-content:space-between",
    "display:flex;overflow:auto;align-items:center",
    "display:grid",
    "display:grid;grid-template:auto 20px / 1fr 2fr;gap:5px",
    "display:inline-grid;grid-template-columns:repeat(2,auto);place-items:center",
    "display:grid;grid-template-columns:repeat(auto-fit,minmax(60px,1fr));grid-auto-rows:20%",
    "display:grid;position:relative;grid-auto-flow:column dense;align-items:baseline",
    "grid-area:2 / 2",
    "grid-column:span 2;justify-self:end",
    "position:absolute;inset:0;grid-area:1 / 1 / 2 / 2",
    "justify-self:center",
    "justify-items:end",
    "overflow:auto;height:100%",
    "display:table",
    "display:table;border-spacing:5px;height:90px",
    "display:inline-table;border-collapse:collapse",
    "display:table;table-layout:fixed;width:50%",
    "display:table-row-group",
    "display:table-header-group;position:relative",
    "display:table-row",
    "display:table-row;height:40px",
    "display:table-cell",
    "display:table-cell;width:30%;vertical-align:middle",
    "display:table-cell;height:50%;border:4px solid",
    "display:table-column;width:40px",
    "display:table-caption;caption-side:bottom",
    "visibility:collapse",
    "flex:1",
    "flex:1 0 30px",
    "order:-1",
    "align-self:center;margin-left:auto",
    "float:left",
    "position:absolute",
    "position:absolute;left:5px;bottom:10%",
    "position:absolute;inset:0;margin:auto;max-width:60px",
    "position:fixed;right:0",
    "position:fixed;top:50%;height:20%",
    "position:relative",
    "position:relative",
    "position:relative;left:10%;top:7px",
    "position:sticky;top:0",
    "overflow:hidden",
    "overflow:clip",
    "direction:rtl",
    "direction:rtl;unicode-bidi:isolate",
    "unicode-bidi:bidi-override",
    "direction:rtl;unicode-bidi:isolate-override;display:inline",
    "unicode-bidi:plaintext",
    "width:min-content",
    "aspect-ratio:2;width:40px",
    "min-height:20px",
    "white-space:pre",
    "font-size:2em;width:10em",
    "float:right;width:30px",
    "vertical-align:top",
    "vertical-align:super",
    "line-height:40px",
    "text-align:center",
    "text-align-last:end",
    "text-align:right;text-align-last:justify",
    "text-align-last:match-parent",
];
const NAMES: &[&str] = &[
    "div", "div", "div", "span", "b", "p", "img", "br", "table", "tr", "td", "td",
];

/// All nodes in the body, itself included.
fn nodes(document: &Document) -> Vec<NodeId> {
    let is_body = |node: &NodeId| document.element(*node).is_some_and(|e| e.is_html("body"));
    let mut all = document.descendants(document.root()).map(|(node, _)| node);
    let body = all.find(is_body).unwrap_or(document.root());
    let inside = document.descendants(body).map(|(node, _)| node);
    std::iter::once(body).chain(inside).collect()
}

fn set_style(document: &mut Document, node: NodeId, style: &str) {
    if let Some(element) = document.element_mut(node) {
        element
            .attributes
            .retain(|a| &*a.name != "style" && &*a.name != "data-size");
        for (name, value) in [("style", style), ("data-size", "30 20")] {
            element.attributes.push(Attribute {
                namespace: AttributeNamespace::None,
                name: name.into(),
                value: value.into(),
            });
        }
    }
}

/// Changes something, and gives the nodes whose contents are no longer the same.
fn change(document: &mut Document, random: &mut Random) -> Vec<NodeId> {
    let all = nodes(document);
    let node = all[random.below(all.len())];
    let style = random.pick(STYLES);
    match random.below(10) {
        0..5 => {
            set_style(document, node, style);
            Vec::new()
        }
        5..8 => {
            // Something new, before a node or at the end of one.
            let new = if random.below(3) == 0 {
                NodeData::Text(
                    random
                        .pick(&[
                            " ",
                            "word",
                            " a\nb ",
                            "some words that take a line or two of a box ",
                        ])
                        .into(),
                )
            } else {
                NodeData::Element(Element::html(random.pick(NAMES)))
            };
            let Ok(new) = document.create(new) else {
                return Vec::new();
            };
            set_style(document, new, style);
            let (parent, before) = match document.parent(node) {
                Some(parent) if node != all[0] && random.below(2) == 0 => (parent, Some(node)),
                _ => (node, None),
            };
            match document.insert(new, parent, before) {
                Ok(()) => vec![parent],
                Err(_) => Vec::new(),
            }
        }
        8 if node != all[0] => {
            let parent = document.parent(node);
            document.detach(node);
            document.free(node);
            parent.into_iter().collect()
        }
        _ if node != all[0] => {
            // To another place, if that is not in itself.
            let (from, to) = (document.parent(node), all[random.below(all.len())]);
            match document.insert(node, to, None) {
                Ok(()) => from.into_iter().chain([to]).collect(),
                Err(_) => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

/// What the layout has to be told, given the styles before and after.
fn changes(
    document: &Document,
    contents: Vec<NodeId>,
    old: &HashMap<NodeId, Style>,
    new: &HashMap<NodeId, Style>,
) -> Vec<Change> {
    let mut changes: Vec<Change> = contents
        .into_iter()
        .filter(|node| document.data(*node).is_some())
        .map(Change::Contents)
        .collect();
    for (node, _) in document.descendants(document.root()) {
        if let (Some(old), Some(new)) = (old.get(&node), new.get(&node))
            && old.computed.impact(&new.computed) != Impact::None
        {
            changes.push(Change::Style(node));
        }
    }
    changes
}

fn run(seed: u64, steps: usize) {
    let mut random = Random(seed);
    let mut document = parse_document("<body><div>a<p>b</p></div>").expect("a page");
    let mut old = styles(&document);
    let mut layout = {
        let source = Source {
            document: &document,
            style: &|node| old.get(&node),
            scrolls_window: scrolls_window(&document, |node| old.get(&node)),
            special: &|node| special_in_test(&document, node),
        };
        Layout::new(&source).expect("few boxes")
    };
    for step in 0..steps {
        let mut contents = Vec::new();
        for _ in 0..=random.below(3) {
            contents.extend(change(&mut document, &mut random));
        }
        let new = styles(&document);
        let source = Source {
            document: &document,
            style: &|node| new.get(&node),
            scrolls_window: scrolls_window(&document, |node| new.get(&node)),
            special: &|node| special_in_test(&document, node),
        };
        let changes = changes(&document, contents, &old, &new);
        layout.change(&source, &changes).expect("few boxes");
        let updated = layout
            .run(window(), fonts(), 1_000_000)
            .expect("little work");
        let mut fresh = Layout::new(&source).expect("few boxes");
        let expected = fresh
            .run(window(), fonts(), 1_000_000)
            .expect("little work");
        let updated = describe(&updated, layout.boxes());
        let expected = describe(&expected, fresh.boxes());
        if updated != expected {
            let mut lines = updated.lines().zip(expected.lines());
            let first = lines.find(|(a, b)| a != b);
            let styles = nodes(&document).into_iter().map(|node| {
                let element = document.element(node);
                (
                    node,
                    element.map(|e| (e.name.clone(), e.attribute("style").map(str::to_owned))),
                )
            });
            let styles: Vec<_> = styles.collect();
            panic!("seed {seed}, step {step}, {changes:?}\n{first:#?}\n{styles:?}");
        }
        // Boxes that are no longer used are gone.
        assert_eq!(
            layout.boxes().count(),
            fresh.boxes().count(),
            "seed {seed}, step {step}"
        );
        old = new;
    }
}

#[test]
fn the_same_as_from_nothing() {
    std::thread::scope(|scope| {
        for part in 0..4 {
            scope.spawn(move || {
                for seed in 1..=30 {
                    run(seed * 4 + part, 40);
                }
            });
        }
    });
}

#[test]
fn only_what_changed_is_laid_out() {
    let html = format!("<body>{}<p id=t></p>", "<div><p></p></div>".repeat(1000));
    let mut document = parse_document(&html).expect("a page");
    let old = styles(&document);
    let node = nodes(&document).pop().expect("a node");
    let mut layout = {
        let source = Source {
            document: &document,
            style: &|node| old.get(&node),
            scrolls_window: scrolls_window(&document, |node| old.get(&node)),
            special: &|_| None,
        };
        Layout::new(&source).expect("few boxes")
    };
    layout.run(window(), fonts(), 10_000).expect("little work");
    // Nothing changed: one question is enough.
    let again = layout
        .run(window(), fonts(), 1)
        .expect("an answer that was kept");
    set_style(&mut document, node, "height:10px");
    let new = styles(&document);
    let source = Source {
        document: &document,
        style: &|node| new.get(&node),
        scrolls_window: scrolls_window(&document, |node| new.get(&node)),
        special: &|_| None,
    };
    layout
        .change(&source, &[Change::Style(node)])
        .expect("few boxes");
    // The window, the root, and the body with what is in it, but nothing in that.
    let changed = layout.run(window(), fonts(), 1_005).expect("little work");
    assert_ne!(again, changed);
}
