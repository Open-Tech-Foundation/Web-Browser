//! Any text as a page or a fragment, whole and in pieces: both must give the same
//! tree, whole in itself. The first byte is the kind, the second the size of a
//! piece.
//!
//! An input counts as one that reaches this if it makes an element that not every page has.
#![no_main]

use libfuzzer_sys::fuzz_target;
use otf_browser_dom::{Document, NodeData, NodeId};
use otf_browser_fuzz::record;
use otf_browser_html::{Context, LimitReached, Namespace, Options, Parser, Progress};
use otf_browser_page::DomSink;

const CONTEXTS: &[(Namespace, &str)] = &[
    (Namespace::Html, "body"),
    (Namespace::Html, "template"),
    (Namespace::Html, "table"),
    (Namespace::Html, "tr"),
    (Namespace::Html, "td"),
    (Namespace::Html, "select"),
    (Namespace::Html, "frameset"),
    (Namespace::Html, "html"),
    (Namespace::Svg, "svg"),
    (Namespace::Svg, "desc"),
    (Namespace::MathMl, "mi"),
    (Namespace::MathMl, "annotation-xml"),
];

fuzz_target!(|bytes: &[u8]| {
    let [kind, size, html @ ..] = bytes else {
        return record(false);
    };
    let html = String::from_utf8_lossy(html);
    let whole = parse(*kind, [&*html].into_iter());
    let characters: Vec<char> = html.chars().collect();
    let pieces: Vec<String> = characters
        .chunks(usize::from(size % 8) + 1)
        .map(|c| c.iter().collect())
        .collect();
    let cut = parse(*kind, pieces.iter().map(String::as_str));
    assert_eq!(whole.1, cut.1);
    if whole.1.is_ok() {
        assert_eq!(nodes(&whole.0), nodes(&cut.0));
    }
    check(&whole.0);
    let is_own = |(_, _, data): &(NodeId, usize, &NodeData)| match data {
        NodeData::Element(e) => !["html", "head", "body"].iter().any(|name| e.is_html(name)),
        _ => false,
    };
    record(nodes(&whole.0).iter().any(is_own));
});

type Outcome = (Document, Result<Progress, LimitReached>);

fn parse<'a>(kind: u8, pieces: impl Iterator<Item = &'a str>) -> Outcome {
    let sink = DomSink::new(Document::new(3000));
    let options = Options {
        scripting: kind & 0x80 != 0,
    };
    let mut parser = match CONTEXTS.get(usize::from(kind & 0x7F)) {
        Some(&(namespace, name)) => {
            let name = name.to_owned();
            let context = Context {
                namespace,
                name,
                attributes: vec![],
                form: None,
            };
            Parser::fragment(sink, &context, options).unwrap().0
        }
        None => Parser::new(sink, options),
    };
    let mut result = Ok(Progress::Waiting);
    for piece in pieces {
        parser.push(piece);
        result = result.and_then(|_| parser.run(usize::MAX));
    }
    parser.finish();
    result = result.and_then(|_| parser.run(usize::MAX));
    assert_ne!(result, Ok(Progress::Waiting));
    (parser.into_sink().into_document(), result)
}

fn nodes(document: &Document) -> Vec<(NodeId, usize, &NodeData)> {
    let mut all = Vec::new();
    let mut roots = vec![document.root()];
    while let Some(root) = roots.pop() {
        for (node, depth) in document.descendants(root) {
            let data = document.data(node).unwrap();
            if let NodeData::Element(element) = data {
                roots.extend(element.template_contents);
            }
            all.push((node, depth, data));
        }
    }
    all
}

/// Every node is linked both ways, and no text is empty.
fn check(document: &Document) {
    for (node, _, data) in nodes(document) {
        let parent = document.parent(node).unwrap();
        match document.previous(node) {
            Some(previous) => assert_eq!(document.next(previous), Some(node)),
            None => assert_eq!(document.first_child(parent), Some(node)),
        }
        match document.next(node) {
            Some(next) => assert_eq!(document.previous(next), Some(node)),
            None => assert_eq!(document.last_child(parent), Some(node)),
        }
        assert_ne!(data, &NodeData::Text(String::new()));
    }
}
