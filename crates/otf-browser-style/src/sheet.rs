use std::ops::Range;
use std::sync::Arc;

use otf_browser_css::{
    AtRule, Bracket, Content, Contents, Parent, Rule, Rules, SelectorList, Source, Span, TokenKind,
    Value, Values,
};

use crate::declaration::{Declared, Keyword};

/// Who a style sheet is from. The later ones win, except for what is `!important`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Origin {
    /// The browser.
    UserAgent,
    /// The user.
    User,
    /// The page.
    Author,
}

/// A style sheet, read once and then used for many elements.
///
/// It is a flat list of rules. Each knows its layer and the `@media` it is in, so it
/// need not be read again when the window changes.
#[derive(Clone, Debug)]
pub struct StyleSheet {
    pub(crate) origin: Origin,
    pub(crate) source: Arc<Source>,
    /// The first has no condition, and all others are after what they are in.
    pub(crate) groups: Vec<Group>,
    /// The first is no layer, and all others are after what they are in.
    pub(crate) layers: Vec<Layer>,
    pub(crate) items: Vec<Item>,
    pub(crate) declarations: Vec<Declared>,
}

/// An `@media`.
#[derive(Clone, Debug)]
pub(crate) struct Group {
    pub(crate) parent: usize,
    pub(crate) media: Option<Span>,
}

/// A layer, which can be in others and be named more than once.
#[derive(Clone, Debug)]
pub(crate) struct Layer {
    pub(crate) parent: usize,
    pub(crate) name: Option<Box<str>>,
}

/// A place in the style sheet where a layer is named, or a rule in one.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub(crate) group: usize,
    pub(crate) layer: usize,
    pub(crate) rule: Option<StyleRule>,
}

#[derive(Clone, Debug)]
pub(crate) struct StyleRule {
    pub(crate) selectors: SelectorList,
    pub(crate) declarations: Range<usize>,
}

/// A block that is being read.
struct Frame<'a> {
    contents: Reader<'a>,
    group: usize,
    layer: usize,
    /// The selectors of the style rule it is in, and those as `&`.
    selectors: Option<(SelectorList, Parent)>,
    /// Where the declarations begin that no rule has yet.
    first: usize,
}

enum Reader<'a> {
    Sheet(Rules<'a>),
    Block(Contents<'a>),
}

impl StyleSheet {
    /// The browser's own, for how HTML looks where the page says nothing.
    #[must_use]
    pub fn user_agent() -> Self {
        Self::new(include_str!("user_agent.css"), Origin::UserAgent)
    }

    /// Reads a style sheet. What is not valid or not supported is left out.
    #[must_use]
    pub fn new(css: &str, origin: Origin) -> Self {
        let source = Arc::new(Source::new(css));
        let mut sheet = Self {
            origin,
            source: Arc::clone(&source),
            groups: vec![Group {
                parent: 0,
                media: None,
            }],
            layers: vec![Layer {
                parent: 0,
                name: None,
            }],
            items: Vec::new(),
            declarations: Vec::new(),
        };
        let all = Reader::Sheet(source.values().rules());
        // Blocks wait here, since a page can put any number inside each other.
        let mut open = vec![Frame {
            contents: all,
            group: 0,
            layer: 0,
            selectors: None,
            first: 0,
        }];
        while let Some(frame) = open.last_mut() {
            let content = match &mut frame.contents {
                Reader::Sheet(rules) => rules.next().map(Content::Rule),
                Reader::Block(contents) => contents.next(),
            };
            match content {
                Some(Content::Declaration(declaration)) => {
                    // Outside of a style rule, it is for nothing.
                    if frame.selectors.is_some() {
                        sheet
                            .declarations
                            .extend(Declared::read(&source, &declaration));
                    }
                }
                Some(Content::Rule(rule)) => {
                    sheet.end_rule(frame);
                    if let Some(inner) = sheet.read_rule(rule, frame) {
                        open.push(inner);
                    }
                }
                None => {
                    sheet.end_rule(frame);
                    open.pop();
                    if let Some(outer) = open.last_mut() {
                        outer.first = sheet.declarations.len();
                    }
                }
            }
        }
        sheet
    }

    /// Makes a rule of the declarations before another rule, or the end. Those after
    /// a rule are later in the order than it, so they are a rule of their own.
    fn end_rule(&mut self, frame: &mut Frame<'_>) {
        let end = self.declarations.len();
        if let Some((selectors, _)) = &frame.selectors
            && frame.first < end
        {
            self.items.push(Item {
                group: frame.group,
                layer: frame.layer,
                rule: Some(StyleRule {
                    selectors: selectors.clone(),
                    declarations: frame.first..end,
                }),
            });
        }
        frame.first = end;
    }

    /// Gives what is to be read next, if the rule has a block for us.
    fn read_rule<'a>(&mut self, rule: Rule<'a>, outer: &Frame<'a>) -> Option<Frame<'a>> {
        let mut inner = Frame {
            contents: Reader::Block(Values::contents(match &rule {
                Rule::Qualified(rule) => &rule.block,
                Rule::At(rule) => match &rule.block {
                    Some(block) => block,
                    None => {
                        self.name_layers(rule, outer);
                        return None;
                    }
                },
            })),
            group: outer.group,
            layer: outer.layer,
            selectors: outer.selectors.clone(),
            first: self.declarations.len(),
        };
        match rule {
            Rule::Qualified(rule) => {
                let selectors = match &outer.selectors {
                    Some((_, parent)) => SelectorList::parse_nested(&rule.prelude, parent),
                    None => SelectorList::parse(&rule.prelude),
                }?;
                let parent = selectors.to_parent();
                inner.selectors = Some((selectors, parent));
            }
            Rule::At(rule) => match rule.name.to_ascii_lowercase().as_str() {
                "media" => {
                    let media = Some(self.source.span(&rule.prelude));
                    inner.group = self.groups.len();
                    self.groups.push(Group {
                        parent: outer.group,
                        media,
                    });
                }
                "supports" => {
                    if !supports(&rule.prelude) {
                        return None;
                    }
                }
                "layer" => {
                    let mut name = rule.prelude.clone();
                    name.skip_whitespace();
                    let names = if name.is_empty() {
                        vec![None]
                    } else {
                        layer_name(&name)?
                    };
                    inner.layer = self.add_layers(outer.layer, names);
                    self.name_layer(outer.group, inner.layer);
                }
                _ => return None,
            },
        }
        Some(inner)
    }

    /// Reads `@layer a, b;`.
    fn name_layers(&mut self, rule: &AtRule<'_>, outer: &Frame<'_>) {
        if !rule.name.eq_ignore_ascii_case("layer") || outer.selectors.is_some() {
            return;
        }
        let names: Option<Vec<_>> = rule
            .prelude
            .split_commas()
            .map(|name| layer_name(&name))
            .collect();
        for name in names.unwrap_or_default() {
            let layer = self.add_layers(outer.layer, name);
            self.name_layer(outer.group, layer);
        }
    }

    fn name_layer(&mut self, group: usize, layer: usize) {
        self.items.push(Item {
            group,
            layer,
            rule: None,
        });
    }

    /// Adds layers, each in the one before, and gives the last.
    fn add_layers(&mut self, parent: usize, names: Vec<Option<Box<str>>>) -> usize {
        names.into_iter().fold(parent, |parent, name| {
            self.layers.push(Layer { parent, name });
            self.layers.len().saturating_sub(1)
        })
    }
}

/// Reads a name such as `a.b`, without white space in it.
fn layer_name(values: &Values<'_>) -> Option<Vec<Option<Box<str>>>> {
    let mut values = values.clone();
    values.skip_whitespace();
    let mut names = Vec::new();
    loop {
        let Some(Value::Token(TokenKind::Ident(name))) = values.next() else {
            return None;
        };
        if Keyword::from_word(name).is_some() {
            return None;
        }
        names.push(Some(name.clone()));
        if !values.eat(&TokenKind::Delim('.')) {
            break;
        }
    }
    values.skip_whitespace();
    values.is_empty().then_some(names)
}

/// Whether the condition of an `@supports` holds.
fn supports(condition: &Values<'_>) -> bool {
    let holds = condition.condition(&|value| match value {
        Value::Block(Bracket::Round, inside) => {
            let source = Source::new("");
            let is_known = inside
                .as_declaration()
                .is_some_and(|declaration| !Declared::read(&source, &declaration).is_empty());
            // Unlike in `@media`, what is not known is not so.
            inside.is_any_value().then_some(is_known)
        }
        Value::Function(name, inside) if name.eq_ignore_ascii_case("selector") => {
            Some(SelectorList::parse(inside).is_some_and(|list| list.iter().count() == 1))
        }
        Value::Function(_, inside) => inside.is_any_value().then_some(false),
        _ => None,
    });
    holds == Some(true)
}

/// What a `style` attribute declares.
#[derive(Clone, Debug)]
pub(crate) struct Attribute {
    pub(crate) source: Arc<Source>,
    pub(crate) declarations: Vec<Declared>,
}

impl Attribute {
    pub(crate) fn new(css: &str) -> Self {
        let source = Arc::new(Source::new(css));
        let declarations = source
            .values()
            .declarations()
            .flat_map(|declaration| Declared::read(&source, &declaration))
            .collect();
        Self {
            source,
            declarations,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mistake in our own style sheet would only be left out.
    #[test]
    fn our_own_is_valid() {
        let source = Source::new(include_str!("user_agent.css"));
        let mut blocks: Vec<Values<'_>> = Vec::new();
        for rule in source.values().rules() {
            match rule {
                Rule::Qualified(rule) => {
                    assert!(
                        SelectorList::parse(&rule.prelude).is_some(),
                        "{}",
                        rule.prelude.text()
                    );
                    blocks.push(rule.block);
                }
                Rule::At(rule) => assert!(rule.block.is_some(), "{}", rule.name),
            }
        }
        assert!(blocks.len() > 50);
        for content in blocks.iter().flat_map(Values::contents) {
            let Content::Declaration(declaration) = content else {
                panic!("a rule in a rule");
            };
            let is_known = !Declared::read(&source, &declaration).is_empty();
            assert!(
                is_known,
                "{}: {}",
                declaration.name,
                declaration.value.text()
            );
        }
    }
}
