use std::collections::HashMap;
use std::hash::Hash;

use crate::selector::{
    Among, Attribute, AttributeTest, Case, Combinator, Direction, Operator, Place, Selector,
    SelectorList, Simple, Specificity, State,
};

/// What a selector asks of an element, and of those around it. All of these are
/// elements: text and comments are not told of.
pub trait Element: Copy + Eq + Hash {
    /// The element it is in.
    fn parent(&self) -> Option<Self>;
    /// The one before it, in the same parent.
    fn previous(&self) -> Option<Self>;
    /// The one after it, in the same parent.
    fn next(&self) -> Option<Self>;
    /// The first one in it.
    fn first_child(&self) -> Option<Self>;

    /// Its name, without a prefix.
    fn name(&self) -> &str;
    /// Whether it is HTML, where names have no case.
    fn is_html(&self) -> bool;
    /// Whether another has the same name and namespace.
    fn is_same_type(&self, other: &Self) -> bool;
    /// Whether this is its ID.
    fn has_id(&self, id: &str) -> bool;
    /// Whether this is one of its classes.
    fn has_class(&self, class: &str) -> bool;
    /// Whether it has an attribute of this name whose value passes a test. Without
    /// `any_namespace`, one that has a namespace does not count.
    fn has_attribute(
        &self,
        name: &str,
        any_namespace: bool,
        test: &mut dyn FnMut(&str) -> bool,
    ) -> bool;

    /// Whether it is the root of the document.
    fn is_root(&self) -> bool;
    /// Whether it has no element and no text in it.
    ///
    /// Selectors 4 would let it have white space. No browser is known to do that, and
    /// Web Platform Tests expect that white space counts, so pages rely on it.
    fn is_empty(&self) -> bool;
    /// Its language, by the nearest `lang`. Nothing if there is none, or an empty
    /// one.
    fn language(&self) -> &str;
    /// Its direction, by the nearest `dir`. This is not the property of CSS.
    fn direction(&self) -> Direction;
    /// Whether it is in a state.
    fn is(&self, state: State) -> bool;
}

/// How many places of elements are kept. With more, all are given up: it takes work to
/// find them again, but no page can fill the memory.
const MAX_PLACES: usize = 500_000;

/// The work of finding and keeping one place, if a question is 1.
const PLACE_WORK: u64 = 16;

/// What many questions to one unchanged document have in common.
///
/// Some selectors ask for much work, such as `:has()` in each of many elements, and
/// a page can have any number of them. So there is a budget. When it is used up,
/// nothing matches any more, and [`is_exhausted`](Self::is_exhausted) tells.
#[derive(Debug)]
pub struct Context<'s, E> {
    scope: Option<E>,
    anchor: Option<E>,
    left: u64,
    /// The places of elements among others, from 1; 0 for one that is not among
    /// them.
    places: HashMap<(Group<'s>, bool, E), i32>,
}

/// Among which siblings a place is.
#[derive(Clone, Copy, Debug)]
enum Group<'s> {
    All,
    SameType,
    Matching(&'s SelectorList),
}

impl Group<'_> {
    /// The list lives as long as the context, so where it is tells which it is.
    fn key(&self) -> usize {
        match self {
            Self::All => 0,
            Self::SameType => 1,
            Self::Matching(list) => std::ptr::from_ref(*list).addr(),
        }
    }
}

impl PartialEq for Group<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for Group<'_> {}

impl Hash for Group<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

impl<'s, E: Element> Context<'s, E> {
    /// A context with a budget: about how many questions elements may be asked.
    #[must_use]
    pub fn new(budget: u64) -> Self {
        Self {
            scope: None,
            anchor: None,
            left: budget,
            places: HashMap::new(),
        }
    }

    /// The same, where `:scope` is this element and not the root.
    #[must_use]
    pub fn with_scope(scope: E, budget: u64) -> Self {
        Self {
            scope: Some(scope),
            ..Self::new(budget)
        }
    }

    /// Whether the budget is used up. Answers since then are of no use.
    #[must_use]
    pub fn is_exhausted(&self) -> bool {
        self.left == 0
    }

    /// How much is left of the budget.
    #[must_use]
    pub fn left(&self) -> u64 {
        self.left
    }

    fn spend(&mut self) -> bool {
        self.left = self.left.saturating_sub(1);
        self.left > 0
    }

    /// The place of an element among its siblings.
    fn place(&mut self, element: E, group: Group<'s>, from_end: bool) -> i32 {
        if let Some(place) = self.places.get(&(group, from_end, element)) {
            return *place;
        }
        if self.places.len() > MAX_PLACES {
            self.places.clear();
        }
        // All of them at once: they will be asked for too.
        let step = |e: &E| if from_end { e.next() } else { e.previous() };
        let mut first = element;
        while let Some(before) = step(&first) {
            if !self.spend() {
                return 0;
            }
            first = before;
        }
        let mut siblings = vec![first];
        let mut last = first;
        while let Some(after) = if from_end {
            last.previous()
        } else {
            last.next()
        } {
            siblings.push(after);
            last = after;
        }
        let mut own = 0;
        let mut count = 0_i32;
        let mut types: HashMap<&str, Vec<(&E, i32)>> = HashMap::new();
        for sibling in &siblings {
            self.left = self.left.saturating_sub(PLACE_WORK);
            if self.is_exhausted() {
                return 0;
            }
            let place = match group {
                Group::All => {
                    count = count.saturating_add(1);
                    count
                }
                Group::SameType => {
                    let same_name = types.entry(sibling.name()).or_default();
                    match same_name
                        .iter_mut()
                        .find(|(other, _)| other.is_same_type(sibling))
                    {
                        Some((_, count)) => {
                            *count = count.saturating_add(1);
                            *count
                        }
                        None => {
                            same_name.push((sibling, 1));
                            1
                        }
                    }
                }
                Group::Matching(list) if list.matches(*sibling, self) => {
                    count = count.saturating_add(1);
                    count
                }
                Group::Matching(_) => 0,
            };
            if *sibling == element {
                own = place;
            }
            self.places.insert((group, from_end, *sibling), place);
        }
        own
    }
}

impl SelectorList {
    /// Whether any of them matches an element.
    pub fn matches<'s, E: Element>(&'s self, element: E, context: &mut Context<'s, E>) -> bool {
        self.selectors
            .iter()
            .any(|selector| selector.matches(element, context))
    }

    /// The specificity of the most specific one that matches an element itself, not
    /// a pseudo-element of it.
    pub fn match_specificity<'s, E: Element>(
        &'s self,
        element: E,
        context: &mut Context<'s, E>,
    ) -> Option<Specificity> {
        self.selectors
            .iter()
            .filter(|s| s.pseudo_element.is_none() && s.matches(element, context))
            .map(|s| s.specificity)
            .max()
    }
}

impl Selector {
    /// Whether it matches an element. One with a
    /// [pseudo-element](Self::pseudo_element) matches the element that this belongs
    /// to.
    pub fn matches<'s, E: Element>(&'s self, element: E, context: &mut Context<'s, E>) -> bool {
        // From right to left, always with the nearest element that will do. Others
        // need not be tried once more is found: what is around a nearer one is all
        // that is around a farther one, and more. So one place to go back to is
        // enough for each of the two combinators that leave a choice.
        let mut compounds = self.compounds.iter().rev();
        let Some(mut compound) = compounds.next() else {
            return false;
        };
        let mut element = element;
        let mut inner = None;
        let mut later = None;
        loop {
            let matches = context.spend()
                && compound
                    .simple
                    .iter()
                    .all(|simple| context.spend() && simple.matches(element, context));
            // An answer from before the end of the budget may be wrong, as in `:not()`.
            if context.is_exhausted() {
                return false;
            }
            let next = if matches {
                let combinator = compound.combinator;
                let Some(left) = compounds.next() else {
                    return true;
                };
                compound = left;
                match combinator {
                    Combinator::Child => {
                        // The parent is the same, whichever sibling it was.
                        later = None;
                        element.parent()
                    }
                    Combinator::Next => element.previous(),
                    Combinator::Descendant => {
                        later = None;
                        inner = Some((element, compound, compounds.clone()));
                        None
                    }
                    Combinator::Later => {
                        later = Some((element, compound, compounds.clone()));
                        None
                    }
                }
            } else {
                None
            };
            if let Some(next) = next {
                element = next;
                continue;
            }
            // Go on from the last choice: the next one farther away.
            if let Some((from, at, rest)) = later.take()
                && let Some(previous) = from.previous()
            {
                later = Some((previous, at, rest.clone()));
                (element, compound, compounds) = (previous, at, rest);
            } else if let Some((from, at, rest)) = inner.take()
                && let Some(parent) = from.parent()
            {
                inner = Some((parent, at, rest.clone()));
                (element, compound, compounds) = (parent, at, rest);
            } else {
                return false;
            }
        }
    }

    /// Whether one of these, for `:has()`, finds an element from its anchor.
    fn is_found<'s, E: Element>(&'s self, anchor: E, context: &mut Context<'s, E>) -> bool {
        let combinators = || self.compounds.iter().skip(1).map(|c| c.combinator);
        // How far down it can be.
        let depth = if combinators().any(|c| c == Combinator::Descendant) {
            usize::MAX
        } else {
            combinators().filter(|c| *c == Combinator::Child).count()
        };
        let beside = match combinators().next() {
            Some(Combinator::Next) => {
                // There may be another right after that one.
                combinators()
                    .take_while(|c| *c == Combinator::Next)
                    .count()
                    .max(if combinators().any(|c| c == Combinator::Later) {
                        usize::MAX
                    } else {
                        0
                    })
            }
            Some(Combinator::Later) => usize::MAX,
            _ => return self.is_found_in(anchor, depth, context),
        };
        let siblings = std::iter::successors(anchor.next(), E::next);
        for sibling in siblings.take(beside) {
            if self.matches(sibling, context) || self.is_found_in(sibling, depth, context) {
                return true;
            }
            if context.is_exhausted() {
                return false;
            }
        }
        false
    }

    fn is_found_in<'s, E: Element>(
        &'s self,
        top: E,
        depth: usize,
        context: &mut Context<'s, E>,
    ) -> bool {
        if depth == 0 {
            return false;
        }
        let mut level = 1_usize;
        let mut next = top.first_child();
        while let Some(element) = next {
            if self.matches(element, context) {
                return true;
            }
            if context.is_exhausted() {
                return false;
            }
            next = element.first_child().filter(|_| level < depth);
            if next.is_some() {
                level = level.saturating_add(1);
                continue;
            }
            let mut up = element;
            loop {
                next = up.next();
                if next.is_some() {
                    break;
                }
                level = level.saturating_sub(1);
                match up.parent() {
                    Some(parent) if level > 0 => up = parent,
                    _ => return false,
                }
            }
        }
        false
    }
}

impl Simple {
    fn matches<'s, E: Element>(&'s self, element: E, context: &mut Context<'s, E>) -> bool {
        match self {
            Self::Name(name) => element.name() == name.get(element.is_html()),
            Self::Id(id) => element.has_id(id),
            Self::Class(class) => element.has_class(class),
            Self::Attribute(attribute) => attribute.matches(element),
            Self::Root => element.is_root(),
            Self::Scope => match context.scope {
                Some(scope) => element == scope,
                None => element.is_root(),
            },
            Self::Empty => element.is_empty(),
            Self::Nth(place) => place.matches(element, context),
            Self::Is(list) => list.matches(element, context),
            Self::Not(list) => !list.matches(element, context),
            Self::Has(list) => {
                let outer = context.anchor.replace(element);
                let found = list.iter().any(|s| s.is_found(element, context));
                context.anchor = outer;
                found
            }
            Self::Anchor => context.anchor == Some(element),
            Self::Lang(ranges) => {
                let language = element.language();
                ranges.iter().any(|range| is_in_range(language, range))
            }
            Self::Direction(direction) => element.direction() == *direction,
            Self::State(state) => element.is(*state),
            Self::Never => false,
        }
    }
}

impl Place {
    fn matches<'s, E: Element>(&'s self, element: E, context: &mut Context<'s, E>) -> bool {
        let group = match &self.among {
            Among::All if self.nth.step == 0 && self.nth.offset == 1 => {
                // `:first-child` and `:last-child` need no counting.
                let before = if self.from_end {
                    element.next()
                } else {
                    element.previous()
                };
                return before.is_none();
            }
            Among::All => Group::All,
            Among::SameType => Group::SameType,
            Among::Matching(list) => Group::Matching(list),
        };
        let place = context.place(element, group, self.from_end);
        place > 0 && self.nth.contains(place)
    }
}

impl Attribute {
    fn matches<E: Element>(&self, element: E) -> bool {
        let is_html = element.is_html();
        element.has_attribute(self.name.get(is_html), self.any_namespace, &mut |value| {
            self.test.as_ref().is_none_or(|test| {
                let any_case = match test.case {
                    Case::Any => true,
                    Case::Same => false,
                    Case::ByName => is_html && ANY_CASE.binary_search(&&*self.name.lower).is_ok(),
                };
                test.passes(value, any_case)
            })
        })
    }
}

impl AttributeTest {
    fn passes(&self, value: &str, any_case: bool) -> bool {
        let wanted = &*self.value;
        let same = |a: &[u8]| {
            if any_case {
                a.eq_ignore_ascii_case(wanted.as_bytes())
            } else {
                a == wanted.as_bytes()
            }
        };
        let bytes = value.as_bytes();
        let length = wanted.len();
        match self.operator {
            Operator::Equals => same(bytes),
            Operator::HasWord => {
                !wanted.is_empty() && value.split(is_space).any(|word| same(word.as_bytes()))
            }
            Operator::HasLanguage => {
                bytes.get(..length).is_some_and(same)
                    && matches!(bytes.get(length), None | Some(b'-'))
            }
            Operator::Starts => length > 0 && bytes.get(..length).is_some_and(same),
            Operator::Ends => {
                let start = bytes.len().checked_sub(length);
                length > 0 && start.and_then(|start| bytes.get(start..)).is_some_and(same)
            }
            Operator::Contains if any_case => {
                value
                    .to_ascii_lowercase()
                    .contains(&wanted.to_ascii_lowercase())
                    && length > 0
            }
            Operator::Contains => length > 0 && value.contains(wanted),
        }
    }
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0C' | '\r')
}

/// The attributes whose values have no case in HTML.
const ANY_CASE: &[&str] = &[
    "accept",
    "accept-charset",
    "align",
    "alink",
    "axis",
    "bgcolor",
    "charset",
    "checked",
    "clear",
    "codetype",
    "color",
    "compact",
    "declare",
    "defer",
    "dir",
    "direction",
    "disabled",
    "enctype",
    "face",
    "frame",
    "hreflang",
    "http-equiv",
    "lang",
    "language",
    "link",
    "media",
    "method",
    "multiple",
    "nohref",
    "noresize",
    "noshade",
    "nowrap",
    "readonly",
    "rel",
    "rev",
    "rules",
    "scope",
    "scrolling",
    "selected",
    "shape",
    "target",
    "text",
    "type",
    "valign",
    "valuetype",
    "vlink",
];

/// Whether a language is one of a range, by "extended filtering" of RFC 4647: parts
/// that the range does not name may be left out in it, so `de-DE` is also
/// `de-Latn-DE`.
fn is_in_range(language: &str, range: &str) -> bool {
    if language.is_empty() || range.is_empty() {
        return language.is_empty() && range.is_empty();
    }
    let is_part = |part: &str| {
        part == "*"
            || (1..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric())
    };
    if !range.split('-').all(is_part) {
        return false;
    }
    let mut parts = language.split('-');
    let mut wanted = range.split('-');
    match (parts.next(), wanted.next()) {
        (Some(part), Some(first)) if first == "*" || part.eq_ignore_ascii_case(first) => {}
        _ => return false,
    }
    wanted.filter(|part| *part != "*").all(|wanted| {
        // One letter begins an extension, which is a thing of its own.
        parts
            .by_ref()
            .take_while(|part| part.len() > 1 || part.eq_ignore_ascii_case(wanted))
            .any(|part| part.eq_ignore_ascii_case(wanted))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages() {
        for (language, range, expected) in [
            ("de-DE", "de", true),
            ("DE", "de", true),
            ("den", "de", false),
            ("de-Latn-DE-1996", "de-DE", true),
            ("de-x-DE", "de-DE", false),
            ("de", "de-DE", false),
            ("fr-CH", "*-CH", true),
            ("fr", "*-CH", false),
            ("und", "*", true),
            ("", "*", false),
            ("", "", true),
            ("de", "", false),
            ("de", "dé", false),
        ] {
            assert_eq!(
                is_in_range(language, range),
                expected,
                "{language:?} in {range:?}"
            );
        }
    }

    #[test]
    fn names_are_sorted() {
        assert!(ANY_CASE.is_sorted());
    }
}
