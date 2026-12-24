use otf_browser_css::{Declaration, Source, Span, Values};

use crate::property::Property;

/// What a declaration is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Property(Property),
    /// `all`.
    All,
    /// A custom property, such as `--gap`.
    Custom(Box<str>),
}

/// A declaration that is valid as far as can be told before it is used.
#[derive(Clone, Debug)]
pub(crate) struct Declared {
    pub(crate) target: Target,
    pub(crate) value: Span,
    pub(crate) important: bool,
    /// Whether there is a `var()` in it.
    pub(crate) has_variables: bool,
}

impl Declared {
    /// Reads a declaration. `None` if it is not valid or not supported.
    pub(crate) fn read(source: &Source, declaration: &Declaration<'_>) -> Option<Self> {
        let Declaration {
            name,
            value,
            important,
        } = declaration;
        let target = if name.starts_with("--") {
            // Two dashes alone are kept for later use.
            (name.len() > 2).then(|| Target::Custom((*name).into()))?
        } else if name.eq_ignore_ascii_case("all") {
            Target::All
        } else {
            Target::Property(Property::from_name(name)?)
        };
        if !value.is_declaration_value() {
            return None;
        }
        let has_variables = value.has_variables()?;
        let is_valid = has_variables
            || match target {
                Target::Custom(_) => true,
                Target::All => Keyword::read(value).is_some(),
                Target::Property(_) => !value.is_empty(),
            };
        is_valid.then(|| Self {
            target,
            value: source.span(value),
            important: *important,
            has_variables,
        })
    }
}

/// The values that every property can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keyword {
    Initial,
    Inherit,
    Unset,
    Revert,
    RevertLayer,
    RevertRule,
}

impl Keyword {
    pub(crate) fn read(values: &Values<'_>) -> Option<Self> {
        Self::from_word(values.as_word()?)
    }

    pub(crate) fn from_word(word: &str) -> Option<Self> {
        [
            ("initial", Self::Initial),
            ("inherit", Self::Inherit),
            ("unset", Self::Unset),
            ("revert", Self::Revert),
            ("revert-layer", Self::RevertLayer),
            ("revert-rule", Self::RevertRule),
        ]
        .into_iter()
        .find(|(name, _)| word.eq_ignore_ascii_case(name))
        .map(|(_, keyword)| keyword)
    }
}
