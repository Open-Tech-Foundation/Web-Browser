use std::sync::Arc;

use otf_browser_css::{Declaration, Source, Span, Values};

use crate::property::Longhand;
use crate::shorthand::{Piece, Shorthand};

/// What a declaration is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Property(Longhand),
    /// `all`.
    All,
    /// A custom property, such as `--gap`.
    Custom(Box<str>),
}

/// The value of a declaration.
#[derive(Clone, Debug)]
pub(crate) enum Declaring {
    /// This part of the style sheet.
    Written(Span),
    /// This, which a shorthand means without its being written.
    Meant(&'static str),
    /// This, which a shorthand puts together from what is written.
    Made(Arc<Source>),
    /// Some of this part, which has a `var()` in it. Which, the shorthand can only tell
    /// once that is replaced.
    PartOf(Shorthand, Span),
}

/// A declaration for one property. It is valid as far as can be told before it is
/// used.
#[derive(Clone, Debug)]
pub(crate) struct Declared {
    pub(crate) target: Target,
    pub(crate) value: Declaring,
    pub(crate) important: bool,
    /// Whether there is a `var()` in it.
    pub(crate) has_variables: bool,
}

impl Declared {
    /// Reads a declaration, which can be for many properties. There are none if it is
    /// not valid or not supported.
    pub(crate) fn read(source: &Source, declaration: &Declaration<'_>) -> Vec<Self> {
        Self::try_read(source, declaration).unwrap_or_default()
    }

    fn try_read(source: &Source, declaration: &Declaration<'_>) -> Option<Vec<Self>> {
        let Declaration {
            name,
            value,
            important,
        } = declaration;
        if !value.is_declaration_value() {
            return None;
        }
        let has_variables = value.has_variables()?;
        let declared = |target, value| Self {
            target,
            value,
            important: *important,
            has_variables,
        };
        let span = source.span(value);
        let written = Declaring::Written(span);
        // These are valid for every property, or cannot be looked into yet.
        let is_any = || has_variables || Keyword::read(value).is_some();
        if name.starts_with("--") {
            // Two dashes alone are kept for later use.
            let target = (name.len() > 2).then(|| Target::Custom((*name).into()))?;
            return Some(vec![declared(target, written)]);
        }
        if name.eq_ignore_ascii_case("all") {
            return is_any().then(|| vec![declared(Target::All, written)]);
        }
        if let Some(longhand) = Longhand::from_name(name) {
            let is_valid = is_any() || longhand.ltr.accepts(value);
            return is_valid.then(|| vec![declared(Target::Property(longhand), written)]);
        }
        let shorthand = Shorthand::from_name(name)?;
        if is_any() {
            let value = if has_variables {
                Declaring::PartOf(shorthand, span)
            } else {
                written
            };
            let all = shorthand.longhands();
            return Some(
                all.map(|longhand| declared(Target::Property(longhand), value.clone()))
                    .collect(),
            );
        }
        let pieces = shorthand.expand(value)?.into_iter();
        Some(
            pieces
                .map(|(longhand, piece)| {
                    let value = match piece {
                        Piece::Written(values) => Declaring::Written(source.span(&values)),
                        Piece::Meant(text) => Declaring::Meant(text),
                        Piece::Made(made) => Declaring::Made(made),
                    };
                    declared(Target::Property(longhand), value)
                })
                .collect(),
        )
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
