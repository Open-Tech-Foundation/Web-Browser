/// What the tokeniser produces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    /// `<!DOCTYPE …>`.
    Doctype(Doctype),
    /// `<name …>`.
    StartTag(Tag),
    /// `</name>`, by name. Its attributes mean nothing and are dropped.
    EndTag(String),
    /// `<!--…-->`, and the malformed markup the standard turns into comments.
    Comment(String),
    /// `<?target data>`.
    ProcessingInstruction {
        /// The word after `<?`.
        target: String,
        /// The rest.
        data: String,
    },
    /// Text, never empty. A run of text may come as several of these. In
    /// [`Mode::Data`](crate::Mode::Data) and
    /// [`Mode::CdataSection`](crate::Mode::CdataSection) it can hold U+0000, which
    /// the tree builder deals with.
    Text(String),
    /// The end. Nothing follows it.
    EndOfFile,
}

/// A start tag.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tag {
    /// Its name, with ASCII letters in lower case.
    pub name: String,
    /// In source order, each name once.
    pub attributes: Vec<Attribute>,
    /// Whether it ends with `/>`.
    pub self_closing: bool,
}

/// An attribute of a start tag, or of an element.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Attribute {
    /// Its namespace. In a tag, always none.
    pub namespace: AttributeNamespace,
    /// Its name, without a prefix if it has a namespace. In a tag, ASCII letters
    /// are in lower case.
    pub name: String,
    /// Its value, with character references replaced. Empty if it has none.
    pub value: String,
}

/// The namespaces an attribute can have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AttributeNamespace {
    /// None, as nearly all.
    #[default]
    None,
    /// `xlink:`.
    XLink,
    /// `xml:`.
    Xml,
    /// `xmlns` and `xmlns:`.
    Xmlns,
}

/// A document type declaration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doctype {
    /// Its name, with ASCII letters in lower case, if it has one.
    pub name: Option<String>,
    /// Its public identifier, if it has one.
    pub public_id: Option<String>,
    /// Its system identifier, if it has one.
    pub system_id: Option<String>,
    /// The standard's flag for a malformed declaration.
    pub force_quirks: bool,
}
