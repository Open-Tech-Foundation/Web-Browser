use crate::token::{Bracket, Token, TokenKind};
use crate::values::Values;

/// A rule.
#[derive(Clone, Debug)]
pub enum Rule<'a> {
    /// One that begins with `@`.
    At(AtRule<'a>),
    /// Any other. Nearly always a style rule.
    Qualified(QualifiedRule<'a>),
}

/// A rule such as `@media print { … }` or `@import "a.css";`.
#[derive(Clone, Debug)]
pub struct AtRule<'a> {
    /// Its name, without the `@`, as it was written.
    pub name: &'a str,
    /// What is between the name and the block or the end.
    pub prelude: Values<'a>,
    /// What is in its block, if it has one.
    pub block: Option<Values<'a>>,
}

/// A rule such as `p { … }`.
#[derive(Clone, Debug)]
pub struct QualifiedRule<'a> {
    /// What is before the block: the selector of a style rule.
    pub prelude: Values<'a>,
    /// What is in its block.
    pub block: Values<'a>,
}

/// A declaration such as `color: green !important`.
#[derive(Clone, Debug)]
pub struct Declaration<'a> {
    /// Its name, as it was written.
    pub name: &'a str,
    /// Its value, without `!important` and white space around it.
    pub value: Values<'a>,
    /// Whether it is `!important`.
    pub important: bool,
}

/// What can be in a block.
#[derive(Clone, Debug)]
pub enum Content<'a> {
    /// A declaration.
    Declaration(Declaration<'a>),
    /// A rule.
    Rule(Rule<'a>),
}

impl<'a> Values<'a> {
    /// The rules of a style sheet.
    #[must_use]
    pub fn rules(&self) -> Rules<'a> {
        Rules { rest: self.clone() }
    }

    /// The declarations and rules in a block, in order.
    #[must_use]
    pub fn contents(&self) -> Contents<'a> {
        Contents { rest: self.clone() }
    }

    /// The declarations of a `style` attribute, which can have no rules.
    #[must_use]
    pub fn declarations(&self) -> Declarations<'a> {
        Declarations { rest: self.clone() }
    }

    /// The one rule that this is, if it is one.
    #[must_use]
    pub fn as_rule(&self) -> Option<Rule<'a>> {
        let mut rest = self.clone();
        rest.skip_whitespace();
        let rule = match rest.tokens.first()?.kind {
            TokenKind::AtKeyword(_) => rest.take_at_rule(false).map(Rule::At),
            _ => rest.take_qualified_rule(false).map(Rule::Qualified),
        };
        rest.skip_whitespace();
        rule.filter(|_| rest.is_empty())
    }

    /// The one declaration that this is, if it is one, as in `@supports`.
    #[must_use]
    pub fn as_declaration(&self) -> Option<Declaration<'a>> {
        let mut rest = self.clone();
        rest.skip_whitespace();
        rest.take_declaration(false).filter(|_| rest.is_empty())
    }

    /// Takes an at-rule. The next token must be its name.
    fn take_at_rule(&mut self, nested: bool) -> Option<AtRule<'a>> {
        let TokenKind::AtKeyword(name) = &self.tokens.first()?.kind else {
            return None;
        };
        let (_, rest) = self.split_at(1);
        let end = rest.position_of(|kind| match kind {
            TokenKind::Semicolon | TokenKind::Open(Bracket::Curly) => true,
            TokenKind::Close(Bracket::Curly) => nested,
            _ => false,
        });
        let (prelude, rest) = rest.split_at(end);
        *self = rest;
        let block = self.take_block();
        if block.is_none() {
            self.eat(&TokenKind::Semicolon);
        }
        Some(AtRule {
            name,
            prelude,
            block,
        })
    }

    /// Takes a rule that is not an at-rule. If there is none, skips what there is
    /// instead.
    fn take_qualified_rule(&mut self, nested: bool) -> Option<QualifiedRule<'a>> {
        let end = self.position_of(|kind| match kind {
            TokenKind::Open(Bracket::Curly) => true,
            TokenKind::Semicolon | TokenKind::Close(Bracket::Curly) => nested,
            _ => false,
        });
        let (prelude, rest) = self.split_at(end);
        *self = rest;
        // One that looks like a custom property was meant to be one.
        let mut start = prelude.clone();
        start.skip_whitespace();
        let is_custom = start.eat_custom_name() && {
            start.skip_whitespace();
            start.eat(&TokenKind::Colon)
        };
        if is_custom && nested {
            if matches!(self.tokens.first(), Some(token) if token.kind != TokenKind::Semicolon) {
                *self = self.split_at(self.find_declaration_end(true)).1;
            }
            return None;
        }
        let block = self.take_block()?;
        (!is_custom).then_some(QualifiedRule { prelude, block })
    }

    fn eat_custom_name(&mut self) -> bool {
        let is = matches!(self.tokens.first(),
            Some(Token { kind: TokenKind::Ident(name), .. }) if name.starts_with("--"));
        if is {
            self.next();
        }
        is
    }

    /// Takes what is in a `{}` block, if one comes next.
    fn take_block(&mut self) -> Option<Values<'a>> {
        match self.peek() {
            Some(crate::Value::Block(Bracket::Curly, block)) => {
                self.next();
                Some(block)
            }
            _ => None,
        }
    }

    /// Takes a declaration, up to a `;` that it leaves. If there is none and this is
    /// `nested`, nothing is taken: it can be a rule. Otherwise skips it.
    fn take_declaration(&mut self, nested: bool) -> Option<Declaration<'a>> {
        let declaration = self.read_declaration(nested);
        if declaration.is_some() || !nested {
            *self = self.split_at(self.find_declaration_end(nested)).1;
        }
        declaration
    }

    fn find_declaration_end(&self, nested: bool) -> usize {
        self.position_of(|kind| match kind {
            TokenKind::Semicolon => true,
            TokenKind::Close(Bracket::Curly) => nested,
            _ => false,
        })
    }

    fn read_declaration(&self, nested: bool) -> Option<Declaration<'a>> {
        let mut rest = self.clone();
        let TokenKind::Ident(name) = &rest.tokens.first()?.kind else {
            return None;
        };
        rest.next();
        rest.skip_whitespace();
        if !rest.eat(&TokenKind::Colon) {
            return None;
        }
        rest.skip_whitespace();

        // The places of the last two values, and the end of the last one that is
        // not white space.
        let mut last = [None::<usize>; 2];
        let mut end = 0_usize;
        let mut index = 0_usize;
        let (mut blocks, mut others) = (0_usize, 0_usize);
        let is_custom = name.starts_with("--");
        while let Some(token) = rest.tokens.get(index) {
            let next = index.saturating_add(token.length);
            match token.kind {
                TokenKind::Semicolon => break,
                TokenKind::Close(Bracket::Curly) if nested => break,
                TokenKind::Whitespace => {
                    index = next;
                    continue;
                }
                TokenKind::Open(Bracket::Curly) => blocks = blocks.saturating_add(1),
                _ => others = others.saturating_add(1),
            }
            // Only a block that is the whole value can be in a declaration. To see
            // that late, for each of many rules in a row, would take very long. Two
            // others can still turn out to be `!important`.
            if !is_custom && (blocks > 1 || blocks == 1 && others > 2) {
                return None;
            }
            last = [last[1], Some(index)];
            end = next;
            index = next;
        }
        let kind = |place: Option<usize>| Some(&rest.tokens.get(place?)?.kind);
        let important = matches!(kind(last[0]), Some(TokenKind::Delim('!')))
            && matches!(kind(last[1]), Some(TokenKind::Ident(word))
                if word.eq_ignore_ascii_case("important"));
        if important {
            others = others.saturating_sub(2);
            end = last[0].unwrap_or(0);
        }
        if !is_custom && blocks > 0 && others > 0 {
            return None;
        }
        let (mut value, _) = rest.split_at(end);
        // There can be white space before `!important`. There is none otherwise, but
        // the last value can be brackets that the end of the text closed, with white
        // space in them.
        if important {
            while let Some((last, before)) = value.tokens.split_last()
                && last.kind == TokenKind::Whitespace
            {
                value.tokens = before;
            }
        }
        Some(Declaration {
            name,
            value,
            important,
        })
    }
}

/// See [`Values::rules`].
#[derive(Clone, Debug)]
pub struct Rules<'a> {
    rest: Values<'a>,
}

impl<'a> Iterator for Rules<'a> {
    type Item = Rule<'a>;

    fn next(&mut self) -> Option<Rule<'a>> {
        loop {
            match self.rest.tokens.first()?.kind {
                TokenKind::Whitespace | TokenKind::Cdo | TokenKind::Cdc => {
                    self.rest.next();
                }
                TokenKind::AtKeyword(_) => return self.rest.take_at_rule(false).map(Rule::At),
                _ => {
                    if let Some(rule) = self.rest.take_qualified_rule(false) {
                        return Some(Rule::Qualified(rule));
                    }
                }
            }
        }
    }
}

/// See [`Values::contents`].
#[derive(Clone, Debug)]
pub struct Contents<'a> {
    rest: Values<'a>,
}

impl<'a> Iterator for Contents<'a> {
    type Item = Content<'a>;

    fn next(&mut self) -> Option<Content<'a>> {
        loop {
            match self.rest.tokens.first()?.kind {
                TokenKind::Close(Bracket::Curly) => return None,
                TokenKind::Whitespace | TokenKind::Semicolon => {
                    self.rest.next();
                }
                TokenKind::AtKeyword(_) => {
                    return self
                        .rest
                        .take_at_rule(true)
                        .map(|rule| Content::Rule(Rule::At(rule)));
                }
                _ => {
                    if let Some(declaration) = self.rest.take_declaration(true) {
                        return Some(Content::Declaration(declaration));
                    }
                    if let Some(rule) = self.rest.take_qualified_rule(true) {
                        return Some(Content::Rule(Rule::Qualified(rule)));
                    }
                }
            }
        }
    }
}

/// See [`Values::declarations`].
#[derive(Clone, Debug)]
pub struct Declarations<'a> {
    rest: Values<'a>,
}

impl<'a> Iterator for Declarations<'a> {
    type Item = Declaration<'a>;

    fn next(&mut self) -> Option<Declaration<'a>> {
        loop {
            match self.rest.tokens.first()?.kind {
                TokenKind::Whitespace | TokenKind::Semicolon => {
                    self.rest.next();
                }
                TokenKind::AtKeyword(_) => {
                    self.rest.take_at_rule(false);
                }
                _ => {
                    if let Some(declaration) = self.rest.take_declaration(false) {
                        return Some(declaration);
                    }
                }
            }
        }
    }
}
