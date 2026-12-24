use std::fmt;

use otf_browser_css::Values;

use super::{Reader, optional, word};

/// What kind of box an element makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    /// None, also not for what is in it.
    None,
    /// None, but what is in it does.
    Contents,
    /// A box.
    Box {
        /// How it is among the others.
        outside: Outside,
        /// How what is in it is laid out.
        inside: Inside,
        /// Whether it has a marker.
        is_list_item: bool,
    },
    /// A part of a table.
    Table(TablePart),
}

/// How a box is among others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside {
    /// Below the one before.
    Block,
    /// In a line.
    Inline,
}

/// How what is in a box is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inside {
    /// As text, or below each other.
    Flow,
    /// The same, apart from what is around the box.
    FlowRoot,
    /// As a table.
    Table,
    /// As a flexbox.
    Flex,
    /// As a grid.
    Grid,
}

/// A part of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "they say it themselves")]
pub enum TablePart {
    RowGroup,
    HeaderGroup,
    FooterGroup,
    Row,
    ColumnGroup,
    Column,
    Cell,
    Caption,
}

const PARTS: [(&str, TablePart); 8] = [
    ("table-row-group", TablePart::RowGroup),
    ("table-header-group", TablePart::HeaderGroup),
    ("table-footer-group", TablePart::FooterGroup),
    ("table-row", TablePart::Row),
    ("table-column-group", TablePart::ColumnGroup),
    ("table-column", TablePart::Column),
    ("table-cell", TablePart::Cell),
    ("table-caption", TablePart::Caption),
];

const INSIDES: [(&str, Inside); 5] = [
    ("flow", Inside::Flow),
    ("flow-root", Inside::FlowRoot),
    ("table", Inside::Table),
    ("flex", Inside::Flex),
    ("grid", Inside::Grid),
];

impl Display {
    /// In a line, as text.
    pub const INLINE: Self = Self::new(Outside::Inline, Inside::Flow);
    /// Below the one before.
    pub const BLOCK: Self = Self::new(Outside::Block, Inside::Flow);

    const fn new(outside: Outside, inside: Inside) -> Self {
        Self::Box {
            outside,
            inside,
            is_list_item: false,
        }
    }

    /// What it is where only a block can be, such as when it floats.
    #[must_use]
    pub fn as_block(self) -> Self {
        match self {
            Self::None | Self::Contents => self,
            Self::Table(_) => Self::BLOCK,
            Self::Box {
                outside,
                inside,
                is_list_item,
            } => Self::Box {
                outside: Outside::Block,
                // `inline-block` was there before `flow-root`, and becomes a plain block.
                inside: match (outside, inside) {
                    (Outside::Inline, Inside::FlowRoot) => Inside::Flow,
                    _ => inside,
                },
                is_list_item,
            },
        }
    }

    /// Whether what is in it can only be blocks: the items of a flexbox or grid.
    #[must_use]
    pub fn has_items(self) -> bool {
        matches!(
            self,
            Self::Box {
                inside: Inside::Flex | Inside::Grid,
                ..
            }
        )
    }
}

impl fmt::Display for Display {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (outside, inside, is_list_item) = match *self {
            Self::None => return f.write_str("none"),
            Self::Contents => return f.write_str("contents"),
            Self::Table(part) => {
                let name = PARTS.iter().find(|(_, other)| *other == part);
                return f.write_str(name.map_or("", |(name, _)| name));
            }
            Self::Box {
                outside,
                inside,
                is_list_item,
            } => (outside, inside, is_list_item),
        };
        let inside = match (outside, inside) {
            (Outside::Inline, Inside::FlowRoot) if !is_list_item => {
                return f.write_str("inline-block");
            }
            (_, Inside::Flow) if is_list_item => "",
            (Outside::Block, Inside::Flow) => return f.write_str("block"),
            (Outside::Inline, Inside::Flow) => return f.write_str("inline"),
            (_, Inside::FlowRoot) => "flow-root",
            (_, Inside::Table) => "table",
            (_, Inside::Flex) => "flex",
            (_, Inside::Grid) => "grid",
        };
        match (outside, is_list_item) {
            (Outside::Block, false) => f.write_str(inside),
            (Outside::Inline, false) => write!(f, "inline-{inside}"),
            (_, true) => {
                if outside == Outside::Inline {
                    f.write_str("inline ")?;
                }
                if !inside.is_empty() {
                    write!(f, "{inside} ")?;
                }
                f.write_str("list-item")
            }
        }
    }
}

pub(crate) fn display(values: &mut Values<'_>, reader: &Reader) -> Option<Display> {
    let first = values.clone().take_one()?.as_word()?.to_ascii_lowercase();
    let single = match first.as_str() {
        "none" => Some(Display::None),
        "contents" => Some(Display::Contents),
        "inline-block" => Some(Display::new(Outside::Inline, Inside::FlowRoot)),
        "inline-table" => Some(Display::new(Outside::Inline, Inside::Table)),
        "inline-flex" => Some(Display::new(Outside::Inline, Inside::Flex)),
        "inline-grid" => Some(Display::new(Outside::Inline, Inside::Grid)),
        name => PARTS
            .iter()
            .find(|(part, _)| *part == name)
            .map(|(_, part)| Display::Table(*part)),
    };
    if single.is_some() {
        values.take_one();
        return single;
    }
    let mut outside = None;
    let mut inside = None;
    let mut is_list_item = false;
    while let Some(word) = optional(values, reader, |values, _| {
        word(values).map(str::to_ascii_lowercase)
    }) {
        let found = INSIDES.iter().find(|(name, _)| *name == word);
        match word.as_str() {
            "block" if outside.is_none() => outside = Some(Outside::Block),
            "inline" if outside.is_none() => outside = Some(Outside::Inline),
            "list-item" if !is_list_item => is_list_item = true,
            _ if inside.is_none() => inside = Some(found?.1),
            _ => return None,
        }
    }
    if is_list_item && !matches!(inside, None | Some(Inside::Flow | Inside::FlowRoot)) {
        return None;
    }
    Some(Display::Box {
        outside: outside.unwrap_or(Outside::Block),
        inside: inside.unwrap_or(Inside::Flow),
        is_list_item,
    })
}
