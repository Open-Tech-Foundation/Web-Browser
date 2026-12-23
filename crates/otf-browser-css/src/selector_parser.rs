use crate::nth::Nth;
use crate::selector::{
    Among, Attribute, AttributeTest, Case, Combinator, Compound, Direction, MAX_DEPTH, Name,
    Operator, Parent, Place, PseudoElement, Selector, SelectorList, Simple, Specificity, State,
};
use crate::token::{Bracket, TokenKind};
use crate::values::{Value, Values};

impl SelectorList {
    /// Reads the selectors of a style rule. `None` if any is not valid or not
    /// supported, and then the rule is to be dropped.
    #[must_use]
    pub fn parse(values: &Values<'_>) -> Option<Self> {
        let scope = Scope {
            parent: None,
            level: 0,
            in_function: false,
            in_has: false,
        };
        scope.list(values, Start::Compound)
    }

    /// The same for a rule inside another style rule, where selectors can begin
    /// with a combinator.
    #[must_use]
    pub fn parse_nested(values: &Values<'_>, parent: &Parent) -> Option<Self> {
        let scope = Scope {
            parent: Some(parent),
            level: 0,
            in_function: false,
            in_has: false,
        };
        scope.list(values, Start::Nested)
    }
}

/// How a selector can begin.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Start {
    Compound,
    /// With a combinator too. What it relates to is `&`, or without a combinator
    /// only if there is no `&` in it.
    Nested,
    /// The same, but it relates to the element that `:has()` is asked of, always.
    Has,
}

/// Where a selector is.
#[derive(Clone, Copy)]
struct Scope<'p> {
    parent: Option<&'p Parent>,
    level: u8,
    in_function: bool,
    in_has: bool,
}

/// A selector while it is being read.
#[derive(Default)]
struct Draft {
    compounds: Vec<Compound>,
    pseudo_element: Option<PseudoElement>,
    specificity: Specificity,
    depth: u8,
}

impl Draft {
    fn push(&mut self, simple: Simple, specificity: Specificity) {
        let depth = match &simple {
            Simple::Is(list) | Simple::Not(list) | Simple::Has(list) => list.depth,
            Simple::Nth(Place {
                among: Among::Matching(list),
                ..
            }) => list.depth,
            _ => 0,
        };
        self.depth = self.depth.max(depth);
        self.specificity.add(specificity);
        if let Some(compound) = self.compounds.last_mut() {
            compound.simple.push(simple);
        }
    }

    fn begin(&mut self, combinator: Combinator) {
        self.compounds.push(Compound {
            combinator,
            simple: Vec::new(),
        });
    }
}

impl<'p> Scope<'p> {
    /// The scope inside a function, unless that is too deep.
    fn inside(self) -> Option<Self> {
        let level = self
            .level
            .checked_add(1)
            .filter(|level| *level < MAX_DEPTH)?;
        Some(Self {
            level,
            in_function: true,
            ..self
        })
    }

    /// Selectors of which each must be valid.
    fn list(self, values: &Values<'_>, start: Start) -> Option<SelectorList> {
        let selectors: Option<Vec<Selector>> = split(values)
            .map(|part| self.selector(part, start))
            .collect();
        SelectorList::new(selectors?)
    }

    /// Selectors of which those that are not valid are left out.
    fn forgiving_list(self, values: &Values<'_>) -> Option<SelectorList> {
        if !values.is_any_value() {
            return None;
        }
        SelectorList::new(
            split(values)
                .filter_map(|part| self.selector(part, Start::Compound))
                .collect(),
        )
    }

    fn selector(self, mut values: Values<'_>, start: Start) -> Option<Selector> {
        let mut draft = Draft::default();
        values.skip_whitespace();
        let combinator = match start {
            Start::Compound => None,
            Start::Nested | Start::Has => take_combinator(&mut values),
        };
        let is_relative = match start {
            Start::Compound => false,
            Start::Nested => combinator.is_some() || !values.contains(&TokenKind::Delim('&')),
            Start::Has => true,
        };
        if is_relative {
            draft.begin(Combinator::Descendant);
            if start == Start::Has {
                draft.push(Simple::Anchor, Specificity::default());
            } else {
                self.push_parent(&mut draft);
            }
        }
        let mut combinator = combinator.unwrap_or(Combinator::Descendant);
        loop {
            values.skip_whitespace();
            draft.begin(combinator);
            self.compound(&mut values, &mut draft)?;
            let space = values.eat(&TokenKind::Whitespace);
            values.skip_whitespace();
            if values.is_empty() {
                break;
            }
            // Nothing is inside or next to a pseudo-element.
            if draft.pseudo_element.is_some() {
                return None;
            }
            combinator = match take_combinator(&mut values) {
                Some(combinator) => combinator,
                None if space => Combinator::Descendant,
                None => return None,
            };
        }
        Some(Selector {
            compounds: draft.compounds.into(),
            pseudo_element: draft.pseudo_element,
            specificity: draft.specificity,
            depth: draft.depth,
        })
    }

    /// `&`.
    fn push_parent(self, draft: &mut Draft) {
        match self.parent {
            Some(Parent(list)) => draft.push(Simple::Is(list.clone()), list.specificity()),
            None => draft.push(Simple::Scope, Specificity::default()),
        }
    }

    /// Reads as much as is about one element. There must be something.
    fn compound(self, values: &mut Values<'_>, draft: &mut Draft) -> Option<()> {
        let mut is_empty = true;
        if let Some(name) = take_name(values)? {
            is_empty = false;
            // Every element is in a namespace.
            if name.namespace == Namespace::None {
                draft.push(Simple::Never, Specificity::default());
            }
            if let Some(name) = name.local {
                draft.push(Simple::Name(Name::new(name)), Specificity::NAME);
            }
        }
        loop {
            let mut next = values.clone();
            match next.next() {
                Some(Value::Token(TokenKind::Hash { name, is_id: true })) => {
                    draft.push(Simple::Id(name.clone()), Specificity::ID);
                }
                Some(Value::Token(TokenKind::Delim('.'))) => {
                    let Some(Value::Token(TokenKind::Ident(name))) = next.next() else {
                        return None;
                    };
                    draft.push(Simple::Class(name.clone()), Specificity::CLASS);
                }
                Some(Value::Token(TokenKind::Delim('&'))) => self.push_parent(draft),
                Some(Value::Block(Bracket::Square, inside)) => {
                    let attribute = Box::new(take_attribute(inside)?);
                    draft.push(Simple::Attribute(attribute), Specificity::CLASS);
                }
                Some(Value::Token(TokenKind::Colon)) => {
                    let double = next.eat(&TokenKind::Colon);
                    match next.next()? {
                        Value::Token(TokenKind::Ident(name)) => {
                            let name = name.to_ascii_lowercase();
                            match pseudo_element(&name, double) {
                                Some(pseudo_element) if !self.in_function => {
                                    draft.pseudo_element = Some(pseudo_element);
                                    draft.specificity.add(Specificity::NAME);
                                    *values = next;
                                    return self.after_pseudo_element(values, draft);
                                }
                                None if !double => pseudo_class(&name, draft)?,
                                _ => return None,
                            }
                        }
                        Value::Function(name, inside) if !double => {
                            self.function(&name.to_ascii_lowercase(), inside, draft)?;
                        }
                        _ => return None,
                    }
                }
                _ => return (!is_empty).then_some(()),
            }
            // What was looked at is a part of it.
            is_empty = false;
            *values = next;
        }
    }

    fn function(self, name: &str, mut inside: Values<'_>, draft: &mut Draft) -> Option<()> {
        let nested = self.inside()?;
        match name {
            "is" => {
                let list = nested.forgiving_list(&inside)?;
                let specificity = list.specificity();
                draft.push(Simple::Is(list), specificity);
            }
            "where" => {
                draft.push(
                    Simple::Is(nested.forgiving_list(&inside)?),
                    Specificity::default(),
                );
            }
            "not" => {
                let list = nested.list(&inside, Start::Compound)?;
                let specificity = list.specificity();
                draft.push(Simple::Not(list), specificity);
            }
            "has" if !self.in_has => {
                let list = Self {
                    in_has: true,
                    ..nested
                }
                .list(&inside, Start::Has)?;
                let specificity = list.specificity();
                draft.push(Simple::Has(list), specificity);
            }
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                let nth = Nth::take(&mut inside)?;
                let space = inside.eat(&TokenKind::Whitespace);
                inside.skip_whitespace();
                let mut specificity = Specificity::CLASS;
                let among = if name.ends_with("of-type") {
                    Among::SameType
                } else if inside.is_empty() {
                    Among::All
                } else {
                    let Some(Value::Token(TokenKind::Ident(of))) = inside.next() else {
                        return None;
                    };
                    if !of.eq_ignore_ascii_case("of") || !space {
                        return None;
                    }
                    let list = nested.list(&inside, Start::Compound)?;
                    inside = Values {
                        tokens: &[],
                        ..inside
                    };
                    specificity.add(list.specificity());
                    Among::Matching(list)
                };
                if !inside.is_empty() {
                    return None;
                }
                let from_end = name.starts_with("nth-last");
                draft.push(
                    Simple::Nth(Place {
                        nth,
                        from_end,
                        among,
                    }),
                    specificity,
                );
            }
            "lang" => {
                let ranges: Option<Vec<Box<str>>> = split(&inside)
                    .map(|range| match only(range)? {
                        Value::Token(TokenKind::Ident(range) | TokenKind::String(range)) => {
                            Some(range.clone())
                        }
                        _ => None,
                    })
                    .collect();
                draft.push(Simple::Lang(ranges?.into()), Specificity::CLASS);
            }
            "dir" => {
                let Value::Token(TokenKind::Ident(direction)) = only(inside)? else {
                    return None;
                };
                let simple = match direction.to_ascii_lowercase().as_str() {
                    "ltr" => Simple::Direction(Direction::Ltr),
                    "rtl" => Simple::Direction(Direction::Rtl),
                    _ => Simple::Never,
                };
                draft.push(simple, Specificity::CLASS);
            }
            _ => return None,
        }
        Some(())
    }

    /// Reads the states of a pseudo-element itself, as in `::before:hover`. We do
    /// not know those yet, so none is ever so.
    fn after_pseudo_element(self, values: &mut Values<'_>, draft: &mut Draft) -> Option<()> {
        while values.eat(&TokenKind::Colon) {
            let mut specificity = Specificity::CLASS;
            let holds = match values.next()? {
                Value::Token(TokenKind::Ident(name)) => {
                    State::from_name(&name.to_ascii_lowercase())
                        .filter(|state| state.is_action())?;
                    false
                }
                Value::Function(name, inside) => {
                    let nested = self.inside()?;
                    let name = name.to_ascii_lowercase();
                    let forgiving = match name.as_str() {
                        "is" | "where" => true,
                        "not" => false,
                        _ => return None,
                    };
                    specificity = Specificity::default();
                    let mut any = false;
                    for mut part in split(&inside) {
                        let mut inner = Draft::default();
                        inner.begin(Combinator::Descendant);
                        part.skip_whitespace();
                        let valid = !part.is_empty()
                            && nested.after_pseudo_element(&mut part, &mut inner).is_some();
                        part.skip_whitespace();
                        if valid && part.is_empty() {
                            any |= inner.compounds.iter().all(|c| c.simple.is_empty());
                            specificity = specificity.max(inner.specificity);
                        } else if !forgiving {
                            return None;
                        }
                    }
                    if name == "where" {
                        specificity = Specificity::default();
                    }
                    any != (name == "not")
                }
                _ => return None,
            };
            draft.specificity.add(specificity);
            if !holds {
                draft.push(Simple::Never, Specificity::default());
            }
        }
        Some(())
    }
}

fn pseudo_element(name: &str, double: bool) -> Option<PseudoElement> {
    Some(match name {
        // These are so old that they can have one colon.
        "before" => PseudoElement::Before,
        "after" => PseudoElement::After,
        "first-line" => PseudoElement::FirstLine,
        "first-letter" => PseudoElement::FirstLetter,
        _ if !double => return None,
        "marker" => PseudoElement::Marker,
        "selection" => PseudoElement::Selection,
        "placeholder" => PseudoElement::Placeholder,
        "file-selector-button" => PseudoElement::FileSelectorButton,
        "backdrop" => PseudoElement::Backdrop,
        "details-content" => PseudoElement::DetailsContent,
        _ => return None,
    })
}

fn pseudo_class(name: &str, draft: &mut Draft) -> Option<()> {
    let place = |from_end, among| {
        Simple::Nth(Place {
            nth: Nth { step: 0, offset: 1 },
            from_end,
            among,
        })
    };
    let simple = match name {
        "root" => Simple::Root,
        "scope" => Simple::Scope,
        "empty" => Simple::Empty,
        "visited" => Simple::Never,
        "first-child" => place(false, Among::All),
        "last-child" => place(true, Among::All),
        "first-of-type" => place(false, Among::SameType),
        "last-of-type" => place(true, Among::SameType),
        "only-child" => {
            draft.push(place(false, Among::All), Specificity::default());
            place(true, Among::All)
        }
        "only-of-type" => {
            draft.push(place(false, Among::SameType), Specificity::default());
            place(true, Among::SameType)
        }
        _ => Simple::State(State::from_name(name)?),
    };
    draft.push(simple, Specificity::CLASS);
    Some(())
}

/// The parts between commas. Unlike [`Values::split_commas`], nothing is one empty
/// part, and so is nothing after a last comma.
fn split<'a>(values: &Values<'a>) -> impl Iterator<Item = Values<'a>> + use<'a> {
    let mut rest = Some(values.clone());
    std::iter::from_fn(move || {
        let values = rest.take()?;
        let (part, mut after) =
            values.split_at(values.position_of(|kind| *kind == TokenKind::Comma));
        if after.next().is_some() {
            rest = Some(after);
        }
        Some(part)
    })
}

/// The one value there is, without white space around it.
fn only(mut values: Values<'_>) -> Option<Value<'_>> {
    values.skip_whitespace();
    let value = values.next()?;
    values.skip_whitespace();
    values.is_empty().then_some(value)
}

fn take_combinator(values: &mut Values<'_>) -> Option<Combinator> {
    let combinator = match values.peek()? {
        Value::Token(TokenKind::Delim('>')) => Combinator::Child,
        Value::Token(TokenKind::Delim('+')) => Combinator::Next,
        Value::Token(TokenKind::Delim('~')) => Combinator::Later,
        _ => return None,
    };
    values.next();
    Some(combinator)
}

#[derive(PartialEq, Eq)]
enum Namespace {
    Unsaid,
    Any,
    None,
}

/// A name, perhaps with a namespace. `local` is `None` for `*`.
struct QualifiedName<'a> {
    namespace: Namespace,
    local: Option<&'a str>,
}

/// Takes a name if there is one. The outer `None` is for one that is not valid: no
/// prefix is ever declared, since there is no `@namespace` yet.
#[allow(
    clippy::option_option,
    reason = "nothing there is not the same as something wrong"
)]
fn take_name<'a>(values: &mut Values<'a>) -> Option<Option<QualifiedName<'a>>> {
    let bar = TokenKind::Delim('|');
    let local = |values: &mut Values<'a>| match values.next() {
        Some(Value::Token(TokenKind::Ident(name))) => Some(Some(&**name)),
        Some(Value::Token(TokenKind::Delim('*'))) => Some(None),
        _ => None,
    };
    // In `[a|=b]`, the bar is not a part of the name.
    let has_namespace = |values: &Values<'a>| {
        let mut next = values.clone();
        next.eat(&bar) && local(&mut next).is_some()
    };
    if has_namespace(values) {
        values.next();
        return Some(Some(QualifiedName {
            namespace: Namespace::None,
            local: local(values)?,
        }));
    }
    let mut next = values.clone();
    let Some(first) = local(&mut next) else {
        return Some(None);
    };
    *values = next;
    if !has_namespace(values) {
        return Some(Some(QualifiedName {
            namespace: Namespace::Unsaid,
            local: first,
        }));
    }
    values.next();
    let local = local(values)?;
    first.is_none().then_some(Some(QualifiedName {
        namespace: Namespace::Any,
        local,
    }))
}

/// Reads what is between `[` and `]`.
fn take_attribute(mut values: Values<'_>) -> Option<Attribute> {
    values.skip_whitespace();
    let name = take_name(&mut values)??;
    let mut attribute = Attribute {
        name: Name::new(name.local?),
        any_namespace: name.namespace == Namespace::Any,
        test: None,
    };
    values.skip_whitespace();
    if values.is_empty() {
        return Some(attribute);
    }
    let Value::Token(TokenKind::Delim(sign)) = values.next()? else {
        return None;
    };
    let operator = match sign {
        '=' => Operator::Equals,
        '~' => Operator::HasWord,
        '|' => Operator::HasLanguage,
        '^' => Operator::Starts,
        '$' => Operator::Ends,
        '*' => Operator::Contains,
        _ => return None,
    };
    if *sign != '=' && !values.eat(&TokenKind::Delim('=')) {
        return None;
    }
    values.skip_whitespace();
    let Value::Token(TokenKind::Ident(value) | TokenKind::String(value)) = values.next()? else {
        return None;
    };
    values.skip_whitespace();
    let case = match values.next() {
        None => Case::ByName,
        Some(Value::Token(TokenKind::Ident(flag))) if flag.eq_ignore_ascii_case("i") => Case::Any,
        Some(Value::Token(TokenKind::Ident(flag))) if flag.eq_ignore_ascii_case("s") => Case::Same,
        _ => return None,
    };
    values.skip_whitespace();
    attribute.test = Some(AttributeTest {
        operator,
        value: value.clone(),
        case,
    });
    values.is_empty().then_some(attribute)
}
