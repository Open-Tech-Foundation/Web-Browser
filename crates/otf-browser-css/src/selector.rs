use std::sync::Arc;

use crate::nth::Nth;

/// How many lists of selectors may be inside each other, by `:is()` and the like or
/// by nested rules. One that goes deeper is not valid.
pub(crate) const MAX_DEPTH: u8 = 32;

/// Selectors with commas between them. Cheap to clone.
#[derive(Clone, Debug)]
pub struct SelectorList {
    pub(crate) selectors: Arc<[Selector]>,
    /// How many lists are inside each other here, this one included.
    pub(crate) depth: u8,
}

impl SelectorList {
    pub(crate) fn new(selectors: Vec<Selector>) -> Option<Self> {
        let inside = selectors.iter().map(|s| s.depth).max().unwrap_or(0);
        let depth = inside.saturating_add(1);
        (depth <= MAX_DEPTH).then(|| Self {
            selectors: selectors.into(),
            depth,
        })
    }

    /// The selectors, in order.
    pub fn iter(&self) -> impl Iterator<Item = &Selector> {
        self.selectors.iter()
    }

    /// The highest specificity in it.
    #[must_use]
    pub fn specificity(&self) -> Specificity {
        self.iter().map(|s| s.specificity).max().unwrap_or_default()
    }

    /// What `&` stands for in the rules inside the rule with these selectors.
    #[must_use]
    pub fn to_parent(&self) -> Parent {
        let mut elements: Vec<Selector> = self.iter().cloned().collect();
        elements.retain(|s| s.pseudo_element.is_none());
        Parent(Self {
            selectors: elements.into(),
            depth: self.depth,
        })
    }
}

/// The selectors of the rule that a nested one is in. Those of pseudo-elements are
/// not among them.
#[derive(Clone, Debug)]
pub struct Parent(pub(crate) SelectorList);

/// One selector, such as `nav > a:hover`.
#[derive(Clone, Debug)]
pub struct Selector {
    /// From left to right.
    pub(crate) compounds: Box<[Compound]>,
    pub(crate) pseudo_element: Option<PseudoElement>,
    pub(crate) specificity: Specificity,
    pub(crate) depth: u8,
}

impl Selector {
    /// How specific it is.
    #[must_use]
    pub fn specificity(&self) -> Specificity {
        self.specificity
    }

    /// Something that every element it matches has, to find the selectors that may
    /// match an element without asking all.
    #[must_use]
    pub fn key(&self) -> Key<'_> {
        let mut key = Key::Any;
        for simple in self
            .compounds
            .last()
            .iter()
            .flat_map(|compound| &compound.simple)
        {
            let next = match simple {
                Simple::Id(id) => Key::Id(id),
                Simple::Class(class) => Key::Class(class),
                Simple::Name(name) => Key::Name {
                    written: &name.written,
                    lower: &name.lower,
                },
                // No deeper than `MAX_DEPTH`.
                Simple::Is(list) => match &*list.selectors {
                    [only] => only.key(),
                    _ => Key::Any,
                },
                _ => Key::Any,
            };
            key = key.min(next);
        }
        key
    }

    /// Which part of the elements that match it is for, if not the elements
    /// themselves.
    #[must_use]
    pub fn pseudo_element(&self) -> Option<PseudoElement> {
        self.pseudo_element
    }
}

/// See [`Selector::key`]. The first are those that fewest elements have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key<'a> {
    /// An ID.
    Id(&'a str),
    /// A class.
    Class(&'a str),
    /// A name.
    Name {
        /// As it is, for elements that are not HTML.
        written: &'a str,
        /// In lower case, for HTML.
        lower: &'a str,
    },
    /// Nothing that is known.
    Any,
}

/// How specific a selector is. The greater wins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Specificity {
    /// How many IDs it has.
    pub ids: u32,
    /// How many classes, attributes and pseudo-classes.
    pub classes: u32,
    /// How many names and pseudo-elements.
    pub names: u32,
}

impl Specificity {
    pub(crate) const ID: Self = Self {
        ids: 1,
        classes: 0,
        names: 0,
    };
    pub(crate) const CLASS: Self = Self {
        ids: 0,
        classes: 1,
        names: 0,
    };
    pub(crate) const NAME: Self = Self {
        ids: 0,
        classes: 0,
        names: 1,
    };

    pub(crate) fn add(&mut self, other: Self) {
        self.ids = self.ids.saturating_add(other.ids);
        self.classes = self.classes.saturating_add(other.classes);
        self.names = self.names.saturating_add(other.names);
    }
}

/// What one element must be, and how it relates to the one on its left.
#[derive(Clone, Debug)]
pub(crate) struct Compound {
    /// Of no meaning for the first.
    pub(crate) combinator: Combinator,
    pub(crate) simple: Vec<Simple>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Combinator {
    Descendant,
    Child,
    /// `+`.
    Next,
    /// `~`.
    Later,
}

/// A name, and the same in lower case for HTML elements, where case is of no
/// meaning.
#[derive(Clone, Debug)]
pub(crate) struct Name {
    pub(crate) written: Box<str>,
    pub(crate) lower: Box<str>,
}

impl Name {
    pub(crate) fn new(name: &str) -> Self {
        Self {
            written: name.into(),
            lower: name.to_ascii_lowercase().into(),
        }
    }

    pub(crate) fn get(&self, is_html: bool) -> &str {
        if is_html { &self.lower } else { &self.written }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Simple {
    Name(Name),
    Id(Box<str>),
    Class(Box<str>),
    Attribute(Box<Attribute>),
    Root,
    Scope,
    Empty,
    Nth(Place),
    /// `:is()`, `:where()` and `&`.
    Is(SelectorList),
    Not(SelectorList),
    Has(SelectorList),
    /// The element that `:has()` is asked of.
    Anchor,
    Lang(Box<[Box<str>]>),
    Direction(Direction),
    State(State),
    /// What is valid and never so.
    Never,
}

/// `:nth-child()` and its like.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    pub(crate) nth: Nth,
    pub(crate) from_end: bool,
    pub(crate) among: Among,
}

#[derive(Clone, Debug)]
pub(crate) enum Among {
    All,
    SameType,
    Matching(SelectorList),
}

#[derive(Clone, Debug)]
pub(crate) struct Attribute {
    pub(crate) name: Name,
    pub(crate) any_namespace: bool,
    pub(crate) test: Option<AttributeTest>,
}

#[derive(Clone, Debug)]
pub(crate) struct AttributeTest {
    pub(crate) operator: Operator,
    pub(crate) value: Box<str>,
    pub(crate) case: Case,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Operator {
    Equals,
    /// `~=`.
    HasWord,
    /// `|=`.
    HasLanguage,
    /// `^=`.
    Starts,
    /// `$=`.
    Ends,
    /// `*=`.
    Contains,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Case {
    /// As HTML has it for the attribute.
    ByName,
    Same,
    Any,
}

/// Parts of an element, or next to it, that have a style of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum PseudoElement {
    /// `::before`.
    Before,
    /// `::after`.
    After,
    /// `::first-line`.
    FirstLine,
    /// `::first-letter`.
    FirstLetter,
    /// `::marker`, of a list item.
    Marker,
    /// `::selection`.
    Selection,
    /// `::placeholder`, of a text field.
    Placeholder,
    /// `::file-selector-button`.
    FileSelectorButton,
    /// `::backdrop`, behind a dialog.
    Backdrop,
    /// `::details-content`.
    DetailsContent,
}

/// The two directions of text in a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Left to right.
    Ltr,
    /// Right to left.
    Rtl,
}

/// What an element can be at some time, by its pseudo-class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum State {
    /// `:any-link` and `:link`, which are the same here: a page is never told
    /// where the user has been, so `:visited` matches nothing.
    Link,
    /// `:hover`: the pointer is over it or something in it.
    Hover,
    /// `:active`: the same, while pressed.
    Active,
    /// `:focus`.
    Focus,
    /// `:focus-visible`: it has the focus, and the user should see that.
    FocusVisible,
    /// `:focus-within`: it or something in it has the focus.
    FocusWithin,
    /// `:target`: the address points to it.
    Target,
    /// `:open`, such as `<details open>`.
    Open,
    /// `:defined`: not a custom element that no script has defined.
    Defined,
    /// `:enabled`.
    Enabled,
    /// `:disabled`.
    Disabled,
    /// `:checked`.
    Checked,
    /// `:unchecked`.
    Unchecked,
    /// `:indeterminate`.
    Indeterminate,
    /// `:default`.
    Default,
    /// `:required`.
    Required,
    /// `:optional`.
    Optional,
    /// `:read-only`.
    ReadOnly,
    /// `:read-write`.
    ReadWrite,
    /// `:placeholder-shown`.
    PlaceholderShown,
}

impl State {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "any-link" | "link" => Self::Link,
            "hover" => Self::Hover,
            "active" => Self::Active,
            "focus" => Self::Focus,
            "focus-visible" => Self::FocusVisible,
            "focus-within" => Self::FocusWithin,
            "target" => Self::Target,
            "open" => Self::Open,
            "defined" => Self::Defined,
            "enabled" => Self::Enabled,
            "disabled" => Self::Disabled,
            "checked" => Self::Checked,
            "unchecked" => Self::Unchecked,
            "indeterminate" => Self::Indeterminate,
            "default" => Self::Default,
            "required" => Self::Required,
            "optional" => Self::Optional,
            "read-only" => Self::ReadOnly,
            "read-write" => Self::ReadWrite,
            "placeholder-shown" => Self::PlaceholderShown,
            _ => return None,
        })
    }

    /// Whether it comes from what the user does. A pseudo-element can have these.
    pub(crate) fn is_action(self) -> bool {
        matches!(
            self,
            Self::Hover | Self::Active | Self::Focus | Self::FocusVisible | Self::FocusWithin
        )
    }
}
