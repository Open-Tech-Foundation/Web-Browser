//! Prints the tree that HTML becomes, for `scripts/check-html-tree.py`.
//!
//! Each line of the input is a case: `on` or `off` for scripting; the element that
//! it is a fragment for, such as `td` or `svg:path`, or `-` for a document; how many
//! characters to push at a time or 0 for all; and the HTML in hexadecimal. Each line
//! of the output is the tree in the notation of the html5lib tests, in hexadecimal.

#![forbid(unsafe_code)]

use std::error::Error;
use std::fmt::Write as _;
use std::io::{BufWriter, Write, stdin, stdout};

use otf_browser_dom::{AttributeNamespace, Document, Element, Namespace, NodeData, NodeId};
use otf_browser_html::{Context, Options, Parser, Progress};
use otf_browser_page::{DomSink, MAX_NODES};

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(stdout().lock());
    for line in stdin().lines() {
        for byte in run(&line?)?.bytes() {
            write!(out, "{byte:02x}")?;
        }
        writeln!(out)?;
    }
    Ok(out.flush()?)
}

fn run(case: &str) -> Result<String, Box<dyn Error>> {
    let mut fields = case.split(' ');
    let mut field = || fields.next().ok_or("a field is missing");
    let options = Options {
        scripting: field()? == "on",
    };
    let context = field()?;
    let size: usize = field()?.parse()?;
    let bytes: Result<Vec<u8>, _> = field()?
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(&String::from_utf8_lossy(pair), 16))
        .collect();
    let html = String::from_utf8(bytes?)?;

    let sink = DomSink::new(Document::new(MAX_NODES));
    let (mut parser, root) = if context == "-" {
        let root = sink.document().root();
        (Parser::new(sink, options), root)
    } else {
        let (namespace, name) = match context.split_once(':') {
            Some(("svg", name)) => (otf_browser_html::Namespace::Svg, name),
            Some((_, name)) => (otf_browser_html::Namespace::MathMl, name),
            None => (otf_browser_html::Namespace::Html, context),
        };
        let name = name.to_owned();
        Parser::fragment(
            sink,
            &Context {
                namespace,
                name,
                attributes: vec![],
                form: None,
            },
            options,
        )?
    };
    if size == 0 {
        parser.push(&html);
    } else {
        let characters: Vec<char> = html.chars().collect();
        for piece in characters.chunks(size) {
            parser.push(&piece.iter().collect::<String>());
            while parser.run(1)? == Progress::Working {}
        }
    }
    parser.finish();
    while parser.run(100)? != Progress::Done {}
    Ok(print(parser.sink().document(), root))
}

fn print(document: &Document, root: NodeId) -> String {
    let mut out = String::new();
    // Template contents are apart from the tree, so they wait here for their turn.
    let mut waiting: Vec<(NodeId, usize)> = document.children(root).map(|n| (n, 0)).collect();
    waiting.reverse();
    while let Some((node, depth)) = waiting.pop() {
        let pad = "  ".repeat(depth);
        let below = depth.saturating_add(1);
        let _ = match document.data(node) {
            Some(NodeData::Doctype {
                name,
                public_id,
                system_id,
            }) => {
                let ids = if public_id.is_empty() && system_id.is_empty() {
                    String::new()
                } else {
                    format!(" \"{public_id}\" \"{system_id}\"")
                };
                writeln!(out, "| {pad}<!DOCTYPE {name}{ids}>")
            }
            Some(NodeData::Text(text)) => writeln!(out, "| {pad}\"{text}\""),
            Some(NodeData::Comment(text)) => writeln!(out, "| {pad}<!-- {text} -->"),
            Some(NodeData::ProcessingInstruction { target, data }) => {
                writeln!(out, "| {pad}<?{target} {data}?>")
            }
            Some(NodeData::Element(element)) => {
                out.push_str(&element_lines(element, &pad));
                let mut children: Vec<_> = document.children(node).map(|n| (n, below)).collect();
                if element.is_html("template") {
                    let _ = writeln!(out, "| {pad}  content");
                    if let Some(contents) = element.template_contents {
                        let inside = document.children(contents);
                        children.splice(0..0, inside.map(|n| (n, below.saturating_add(1))));
                    }
                }
                waiting.extend(children.into_iter().rev());
                Ok(())
            }
            _ => writeln!(out, "| {pad}?"),
        };
    }
    out
}

fn element_lines(element: &Element, pad: &str) -> String {
    let prefix = match element.namespace {
        Namespace::Html => "",
        Namespace::Svg => "svg ",
        Namespace::MathMl => "math ",
    };
    let mut attributes: Vec<String> = element
        .attributes
        .iter()
        .map(|a| {
            let prefix = match a.namespace {
                AttributeNamespace::None => "",
                AttributeNamespace::XLink => "xlink ",
                AttributeNamespace::Xml => "xml ",
                AttributeNamespace::Xmlns => "xmlns ",
            };
            format!("| {pad}  {prefix}{}=\"{}\"\n", a.name, a.value)
        })
        .collect();
    attributes.sort();
    format!("| {pad}<{prefix}{}>\n{}", element.name, attributes.concat())
}
