use crate::sink::Namespace;
use crate::token::Attribute;

/// Ends a search for an element "in scope".
pub(crate) const SCOPE: u16 = 1;
/// The same, "in list item scope".
pub(crate) const LIST_SCOPE: u16 = 1 << 1;
/// The same, "in button scope".
pub(crate) const BUTTON_SCOPE: u16 = 1 << 2;
/// The same, "in table scope".
pub(crate) const TABLE_SCOPE: u16 = 1 << 3;
/// In the standard's special category.
pub(crate) const SPECIAL: u16 = 1 << 4;
/// Its end tag can be left out, and is then implied.
pub(crate) const IMPLIED_END: u16 = 1 << 5;
/// The same, when closing "thoroughly".
pub(crate) const IMPLIED_END_THOROUGH: u16 = 1 << 6;
/// Text inside it, though it is MathML, follows the rules of HTML.
pub(crate) const TEXT_POINT: u16 = 1 << 7;
/// Text and tags inside it, though it is not HTML, follow the rules of HTML.
pub(crate) const HTML_POINT: u16 = 1 << 8;

const ALL_SCOPES: u16 = SCOPE | LIST_SCOPE | BUTTON_SCOPE;

/// All that the parser needs to know about an open element. What it is good for
/// is worked out once, since it is asked for at nearly every tag.
#[derive(Clone, Debug)]
pub(crate) struct Shape {
    pub(crate) namespace: Namespace,
    pub(crate) name: String,
    marks: u16,
}

impl Shape {
    pub(crate) fn new(namespace: Namespace, name: &str, attributes: &[Attribute]) -> Self {
        let marks = match namespace {
            Namespace::Html => html(name),
            Namespace::Svg => match name {
                "foreignObject" | "desc" | "title" => ALL_SCOPES | SPECIAL | HTML_POINT,
                _ => 0,
            },
            Namespace::MathMl => match name {
                "mi" | "mo" | "mn" | "ms" | "mtext" => ALL_SCOPES | SPECIAL | TEXT_POINT,
                "annotation-xml" if holds_html(attributes) => ALL_SCOPES | SPECIAL | HTML_POINT,
                "annotation-xml" => ALL_SCOPES | SPECIAL,
                _ => 0,
            },
        };
        Self {
            namespace,
            name: name.to_owned(),
            marks,
        }
    }

    pub(crate) fn has(&self, mark: u16) -> bool {
        self.marks & mark != 0
    }

    /// Whether it is an HTML element of one of these names.
    pub(crate) fn is(&self, names: &[&str]) -> bool {
        self.namespace == Namespace::Html && names.contains(&self.name.as_str())
    }
}

fn holds_html(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|a| {
        a.name == "encoding"
            && ["text/html", "application/xhtml+xml"]
                .iter()
                .any(|kind| a.value.eq_ignore_ascii_case(kind))
    })
}

fn html(name: &str) -> u16 {
    match name {
        "html" | "table" | "template" => ALL_SCOPES | TABLE_SCOPE | SPECIAL,
        "applet" | "marquee" | "object" | "select" => ALL_SCOPES | SPECIAL,
        "caption" | "td" | "th" => ALL_SCOPES | SPECIAL | IMPLIED_END_THOROUGH,
        "ol" | "ul" => LIST_SCOPE | SPECIAL,
        "button" => BUTTON_SCOPE | SPECIAL,
        "dd" | "dt" | "li" | "p" => SPECIAL | IMPLIED_END | IMPLIED_END_THOROUGH,
        "optgroup" | "option" | "rb" | "rp" | "rt" | "rtc" => IMPLIED_END | IMPLIED_END_THOROUGH,
        "colgroup" | "tbody" | "tfoot" | "thead" | "tr" => SPECIAL | IMPLIED_END_THOROUGH,
        "address" | "area" | "article" | "aside" | "base" | "basefont" | "bgsound"
        | "blockquote" | "body" | "br" | "center" | "col" | "details" | "dir" | "div" | "dl"
        | "embed" | "fieldset" | "figcaption" | "figure" | "footer" | "form" | "frame"
        | "frameset" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "head" | "header" | "hgroup"
        | "hr" | "iframe" | "img" | "input" | "keygen" | "link" | "listing" | "main" | "menu"
        | "meta" | "nav" | "noembed" | "noframes" | "noscript" | "param" | "plaintext" | "pre"
        | "script" | "search" | "section" | "source" | "style" | "summary" | "textarea"
        | "title" | "track" | "wbr" | "xmp" => SPECIAL,
        _ => 0,
    }
}
