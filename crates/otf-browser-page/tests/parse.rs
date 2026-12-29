//! HTML to a document: what the tests of others do not cover.

#![forbid(unsafe_code)]

use otf_browser_dom::{Document, NodeData};
use otf_browser_html::{LimitReached, Options, Parser, Progress};
use otf_browser_page::{DomSink, parse_document};

/// The document in a short form: names, texts and brackets.
fn outline(document: &Document) -> String {
    let mut out = String::new();
    let mut open = 0_usize;
    for (node, depth) in document.descendants(document.root()) {
        out.push_str(&")".repeat(open.saturating_sub(depth.saturating_sub(1))));
        open = depth.saturating_sub(1);
        match document.data(node) {
            Some(NodeData::Element(element)) => {
                out.push_str(&element.name);
                for a in &element.attributes {
                    out.push_str(&format!("[{}={}]", a.name, a.value));
                }
                out.push('(');
                open = depth;
            }
            Some(NodeData::Text(text)) => out.push_str(&format!("{text:?}")),
            _ => out.push('?'),
        }
    }
    out + &")".repeat(open)
}

#[test]
fn never_in_quirks_mode() -> Result<(), LimitReached> {
    // In quirks mode the table would be in the paragraph.
    assert_eq!(
        outline(&parse_document("<p><table>")?),
        "html(head()body(p()table()))"
    );
    Ok(())
}

#[test]
fn a_later_html_tag_adds_attributes_but_changes_none() -> Result<(), LimitReached> {
    let document = parse_document("<html lang=ta><body><html lang=en dir=ltr><body id=b>")?;
    assert_eq!(
        outline(&document),
        "html[lang=ta][dir=ltr](head()body[id=b]())"
    );
    Ok(())
}

#[test]
fn keeps_what_screen_readers_will_need() -> Result<(), LimitReached> {
    let document = parse_document("<div role=button aria-label=Back>")?;
    assert_eq!(
        outline(&document),
        "html(head()body(div[role=button][aria-label=Back]()))"
    );
    Ok(())
}

#[test]
fn noscript_is_shown_without_scripts() -> Result<(), LimitReached> {
    let html = "<body><noscript><p>x</noscript>";
    assert_eq!(
        outline(&parse_document(html)?),
        "html(head()body(noscript(p(\"x\"))))"
    );
    let sink = DomSink::new(Document::new(100));
    let mut parser = Parser::new(sink, Options { scripting: true });
    parser.push(html);
    parser.finish();
    assert_eq!(parser.run(usize::MAX)?, Progress::Done);
    assert_eq!(
        outline(parser.sink().document()),
        "html(head()body(noscript(\"<p>x\")))"
    );
    Ok(())
}

#[test]
fn stops_when_asked_and_goes_on() -> Result<(), LimitReached> {
    let mut parser = Parser::new(DomSink::new(Document::new(100)), Options::default());
    assert_eq!(parser.run(10)?, Progress::Waiting);
    parser.push("<p>a<p>b<p>");
    assert_eq!(parser.run(1)?, Progress::Working);
    assert_eq!(parser.run(100)?, Progress::Waiting);
    parser.finish();
    assert_eq!(parser.run(100)?, Progress::Done);
    assert_eq!(parser.run(100)?, Progress::Done);
    assert_eq!(
        outline(parser.sink().document()),
        "html(head()body(p(\"a\")p(\"b\")p()))"
    );
    Ok(())
}

#[test]
fn hostile_pages_end_at_a_limit() {
    let attributes: String = (0..40_000).map(|i| format!("a{i:06} ")).collect();
    let more: String = (0..2000).map(|i| format!("<html a{i}>")).collect();
    for (html, limit) in [
        ("<div>".repeat(2000), LimitReached::Depth),
        ("<b>".repeat(100_000), LimitReached::Depth),
        ("<table><td>".repeat(2000), LimitReached::Depth),
        ("<template>".repeat(2000), LimitReached::Depth),
        ("<svg>".repeat(2000), LimitReached::Depth),
        ("<p>x".repeat(500_001), LimitReached::Nodes),
        (more, LimitReached::Attributes),
        // Each paragraph asks for another copy of all the attributes.
        (
            format!("<p><b {attributes}>{}", "</p><p>x".repeat(1000)),
            LimitReached::Attributes,
        ),
    ] {
        let start = html.get(..20).unwrap_or(&html).to_owned();
        assert_eq!(parse_document(&html).err(), Some(limit), "{start}");
    }
}

#[test]
fn after_a_limit_there_is_no_more() {
    let mut parser = Parser::new(DomSink::new(Document::new(3)), Options::default());
    parser.push("<p>x");
    assert_eq!(parser.run(100), Err(LimitReached::Nodes));
    parser.push("<p>y");
    assert_eq!(parser.run(100), Err(LimitReached::Nodes));
    assert_eq!(parser.sink().document().node_count(), 3);
}

#[test]
fn only_white_space_is_kept_after_a_column_in_a_template() -> Result<(), LimitReached> {
    // Also between other text, which the standard ignores letter by letter.
    let document = parse_document("<template><col>a b\nc</template>")?;
    let nodes = document.descendants(document.root());
    let template = nodes
        .filter_map(|(node, _)| document.element(node)?.template_contents)
        .next();
    let inside = document.descendants(template.unwrap_or(document.root()));
    let texts: Vec<_> = inside
        .filter_map(|(node, _)| match document.data(node) {
            Some(NodeData::Text(text)) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, [" \n"]);
    Ok(())
}
