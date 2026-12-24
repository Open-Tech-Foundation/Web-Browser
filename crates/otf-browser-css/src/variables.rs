use crate::token::{Bracket, Token, TokenKind};
use crate::tokenizer::link;
use crate::values::{Source, Value, Values};

/// How many tokens a value may have once its `var()` are replaced. Without a limit,
/// thirty lines that each use the one before twice would fill all memory.
const MAX_TOKENS: usize = 65_536;
/// How deep fallbacks and names may be inside each other.
const MAX_DEPTH: u8 = 32;

/// What `var()` is given.
struct Arguments<'a> {
    name: Values<'a>,
    fallback: Option<Values<'a>>,
}

impl<'a> Arguments<'a> {
    /// Reads what is between the brackets. `None` if that is not valid.
    fn read(inside: &Values<'a>) -> Option<Self> {
        let comma = inside.position_of(|kind| *kind == TokenKind::Comma);
        let (name, mut rest) = inside.split_at(comma);
        let mut name = part(name)?;
        name.skip_whitespace();
        if name.is_empty() {
            return None;
        }
        let fallback = match rest.next() {
            Some(_) => Some(part(rest)?),
            None => None,
        };
        Some(Self { name, fallback })
    }
}

/// One argument, which can be in `{}`. If it is, that must be all of it.
fn part(values: Values<'_>) -> Option<Values<'_>> {
    if let Some(Value::Block(Bracket::Curly, inside)) = values.clone().only() {
        return Some(inside);
    }
    let refused = |kind: &TokenKind| {
        matches!(
            kind,
            TokenKind::Open(Bracket::Curly) | TokenKind::Semicolon | TokenKind::Delim('!')
        )
    };
    (values.position_of(refused) == values.tokens.len()).then_some(values)
}

impl Values<'_> {
    /// Whether there is any `var()` in them, however deep. `None` if one is not
    /// valid, which makes the whole declaration invalid.
    #[must_use]
    pub fn has_variables(&self) -> Option<bool> {
        let mut has_any = false;
        for index in 0..self.tokens.len() {
            let (_, rest) = self.split_at(index);
            if let Some(inside) = rest.variable() {
                Arguments::read(&inside)?;
                has_any = true;
            }
        }
        Some(has_any)
    }

    /// What is in the brackets of a `var()`, if that comes first.
    fn variable(&self) -> Option<Self> {
        let is = matches!(&self.tokens.first()?.kind, TokenKind::Function(name)
            if name.eq_ignore_ascii_case("var"));
        match self.peek() {
            Some(Value::Function(_, inside)) if is => Some(inside),
            _ => None,
        }
    }

    /// The same values with each `var()` replaced by what `lookup` gives for its
    /// name, or by its fallback. `None` if one has neither, or if the result is too
    /// long.
    pub fn substitute(&self, lookup: &mut Lookup<'_>) -> Option<Source> {
        let mut builder = Builder::default();
        builder.substitute(self, lookup, 0)?;
        Some(builder.finish())
    }
}

/// Gives the value of a custom property: where it is, and which part of that.
pub type Lookup<'l> = dyn FnMut(&str) -> Option<(std::sync::Arc<Source>, Span)> + 'l;

/// Which part of a [`Source`] some values are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    start: usize,
    end: usize,
}

impl Source {
    /// Which part of this some values are, which must be from here.
    #[must_use]
    pub fn span(&self, values: &Values<'_>) -> Span {
        let start = values.tokens.first().map_or(0, |first| {
            self.tokens
                .partition_point(|token| token.start < first.start)
        });
        Span {
            start,
            end: start.saturating_add(values.tokens.len()),
        }
    }

    /// The values that are this part.
    #[must_use]
    pub fn part(&self, span: Span) -> Values<'_> {
        let tokens = self.tokens.get(span.start..span.end).unwrap_or_default();
        Values {
            text: &self.text,
            tokens,
        }
    }
}

/// Puts values from more than one place together.
#[derive(Default)]
struct Builder {
    text: String,
    tokens: Vec<Token>,
}

impl Builder {
    fn finish(mut self) -> Source {
        link(&mut self.tokens);
        Source {
            text: self.text,
            tokens: self.tokens,
        }
    }

    fn push(&mut self, kind: TokenKind, text: &str) -> Option<()> {
        let is_space = |token: &Token| token.kind == TokenKind::Whitespace;
        if kind == TokenKind::Whitespace && self.tokens.last().is_some_and(is_space) {
            return Some(());
        }
        if self.tokens.len() >= MAX_TOKENS {
            return None;
        }
        // So that the text is not read as one token where there are two.
        let is_word =
            |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '%' | '#' | '@' | '.');
        if self.text.ends_with(is_word) && (text.starts_with(is_word) || text.starts_with('(')) {
            self.text.push_str("/**/");
        }
        let start = self.text.len();
        self.text.push_str(text);
        self.tokens.push(Token {
            kind,
            start,
            end: self.text.len(),
            length: 1,
            closed: false,
        });
        Some(())
    }

    fn push_all(&mut self, values: &Values<'_>) -> Option<()> {
        self.copy(values, &mut |_, _| Some(None))
    }

    /// Adds values. For each token, `replace` can add something else instead, and
    /// then tells how many tokens that was for.
    fn copy<'a>(
        &mut self,
        values: &Values<'a>,
        replace: &mut dyn FnMut(&mut Self, &Values<'a>) -> Option<Option<usize>>,
    ) -> Option<()> {
        // What the end of the text closed must be closed here, before more comes.
        let mut open = Vec::new();
        let mut index = 0_usize;
        while let Some(token) = values.tokens.get(index) {
            if let Some(count) = replace(self, &values.split_at(index).1)? {
                index = index.saturating_add(count);
                continue;
            }
            match token.kind {
                TokenKind::Function(_) if !token.closed => open.push(Bracket::Round),
                TokenKind::Open(bracket) if !token.closed => open.push(bracket),
                _ => {}
            }
            let text = values.text.get(token.start..token.end).unwrap_or_default();
            self.push(token.kind.clone(), text)?;
            index = index.saturating_add(1);
        }
        for bracket in open.into_iter().rev() {
            let text = match bracket {
                Bracket::Round => ")",
                Bracket::Square => "]",
                Bracket::Curly => "}",
            };
            self.push(TokenKind::Close(bracket), text)?;
        }
        Some(())
    }

    fn substitute(
        &mut self,
        values: &Values<'_>,
        lookup: &mut Lookup<'_>,
        depth: u8,
    ) -> Option<()> {
        let deeper = depth.checked_add(1).filter(|depth| *depth < MAX_DEPTH)?;
        self.copy(values, &mut |builder, rest| {
            let Some(inside) = rest.variable() else {
                return Some(None);
            };
            let count = rest.tokens.first()?.length;
            let Arguments { name, fallback } = Arguments::read(&inside)?;
            // The name can come from another `var()`.
            let mut named = Self::default();
            let value = named.substitute(&name, lookup, deeper).and_then(|()| {
                let named = named.finish();
                match named.values().only() {
                    Some(Value::Token(TokenKind::Ident(name))) if name.starts_with("--") => {
                        lookup(name)
                    }
                    _ => None,
                }
            });
            match (value, fallback) {
                (Some((source, span)), _) => builder.push_all(&source.part(span))?,
                (None, Some(fallback)) => builder.substitute(&fallback, lookup, deeper)?,
                (None, None) => return None,
            }
            Some(Some(count))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    /// The kinds of the tokens, which is what counts.
    fn kinds(source: &Source) -> Vec<TokenKind> {
        source
            .tokens
            .iter()
            .map(|token| token.kind.clone())
            .collect()
    }

    #[track_caller]
    fn check(css: &str, expected: Option<&str>) {
        let known = Arc::new(Source::new("1px (2px --a"));
        let lookup = &mut |name: &str| {
            let values = known.values();
            let part = match name {
                "--a" => values.split_at(1).0,
                "--open" => values.split_at(2).1,
                "--name" => values.split_at(5).1,
                _ => return None,
            };
            Some((Arc::clone(&known), known.span(&part)))
        };
        let result = Source::new(css).values().substitute(lookup);
        assert_eq!(
            result.as_ref().map(kinds),
            expected.map(|e| kinds(&Source::new(e))),
            "{css}"
        );
        if let Some(result) = result {
            // The brackets are linked as if it had been read like this.
            let expected = Source::new(expected.unwrap_or_default());
            let links = |s: &Source| -> Vec<_> {
                s.tokens
                    .iter()
                    .map(|token| (token.length, token.closed))
                    .collect()
            };
            assert_eq!(links(&result), links(&expected), "{css}");
        }
    }

    #[test]
    fn substitutes() {
        check("a var(--a) b", Some("a 1px b"));
        check("var(--a)var(--a)", Some("1px/**/1px"));
        check("f(var(--a), [VAR( --a )])", Some("f(1px, [1px])"));
        check("var(--no, x, y)", Some(" x, y"));
        check("var(--no,)", Some(""));
        check("var(--no, {x, y})", Some("x, y"));
        check("var(--no, var(--no, var(--a)))", Some("  1px"));
        check("var(--a, var(--no))", Some("1px"));
        check("a var(--no)", None);
        check("var(--no, var(--no))", None);
        check("var(var(--name))", Some("1px"));
        check("var(var(--a), x)", Some(" x"));
        // Brackets that the end of the text closed do not hold what follows.
        check("var(--open) b", Some("(2px --a) b"));
        check("f(var(--open", Some("f((2px --a))"));
    }

    #[test]
    fn what_is_valid() {
        for (css, expected) in [
            ("1px", Some(false)),
            ("var(--a)", Some(true)),
            ("a(b[var(1px)])", Some(true)),
            ("var()", None),
            ("var(--a,!)", None),
            ("var(--a, (!))", Some(true)),
            ("var(--a, var(;))", None),
            ("var({--a} b)", None),
            ("var(--a, {b} c)", None),
        ] {
            assert_eq!(Source::new(css).values().has_variables(), expected, "{css}");
        }
    }

    #[test]
    fn long_and_deep_values_have_an_end() {
        let long = Arc::new(Source::new(&"a ".repeat(1000)));
        let lookup = &mut |_: &str| Some((Arc::clone(&long), long.span(&long.values())));
        assert!(
            Source::new(&"var(--a)".repeat(10))
                .values()
                .substitute(lookup)
                .is_some()
        );
        assert!(
            Source::new(&"var(--a)".repeat(100))
                .values()
                .substitute(lookup)
                .is_none()
        );

        let none = &mut |_: &str| None;
        for depth in [10, 100_000] {
            for open in ["var(--a,", "var("] {
                let css = format!("{}b{}", open.repeat(depth), ")".repeat(depth));
                let source = Source::new(&css);
                assert_eq!(source.values().has_variables(), Some(true));
                let result = source.values().substitute(none);
                assert_eq!(result.is_some(), depth == 10 && open.ends_with(','));
            }
        }
    }
}
