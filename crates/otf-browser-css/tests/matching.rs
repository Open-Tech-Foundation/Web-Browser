//! Selectors against a small tree, compared with a matcher that is as plain as it
//! can be: it tries everything.

#![forbid(unsafe_code)]

use std::fmt::Write;

use otf_browser_css::{Context, Direction, Element, SelectorList, Source, State};

/// Nodes in document order, each with its parent and a name of one letter.
struct Tree(Vec<(Option<usize>, &'static str)>);

#[derive(Clone, Copy)]
struct Node<'a>(&'a Tree, usize);

impl PartialEq for Node<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.1 == other.1
    }
}

impl Eq for Node<'_> {}

impl std::hash::Hash for Node<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.1.hash(state);
    }
}

impl Element for Node<'_> {
    fn parent(&self) -> Option<Self> {
        self.0
            .0
            .get(self.1)
            .and_then(|n| n.0)
            .map(|parent| Self(self.0, parent))
    }
    fn previous(&self) -> Option<Self> {
        let parent = self.parent();
        (0..self.1)
            .rev()
            .map(|n| Self(self.0, n))
            .find(|n| n.parent() == parent)
    }
    fn next(&self) -> Option<Self> {
        let parent = self.parent();
        (0..self.0.0.len())
            .skip(self.1)
            .skip(1)
            .map(|n| Self(self.0, n))
            .find(|n| n.parent() == parent)
    }
    fn first_child(&self) -> Option<Self> {
        (0..self.0.0.len())
            .map(|n| Self(self.0, n))
            .find(|n| n.parent() == Some(*self))
    }
    fn name(&self) -> &str {
        self.0.0.get(self.1).map_or("", |n| n.1)
    }
    fn is_html(&self) -> bool {
        true
    }
    fn is_same_type(&self, other: &Self) -> bool {
        self.name() == other.name()
    }
    fn has_id(&self, _: &str) -> bool {
        false
    }
    fn has_class(&self, _: &str) -> bool {
        false
    }
    fn has_attribute(&self, _: &str, _: bool, _: &mut dyn FnMut(&str) -> bool) -> bool {
        false
    }
    fn is_root(&self) -> bool {
        self.1 == 0
    }
    fn is_empty(&self) -> bool {
        self.first_child().is_none()
    }
    fn language(&self) -> &str {
        ""
    }
    fn direction(&self) -> Direction {
        Direction::Ltr
    }
    fn is(&self, _: State) -> bool {
        false
    }
}

/// A selector: what each compound asks, with the combinator before it.
struct Plain(Vec<(char, Ask)>);

enum Ask {
    Name(&'static str),
    Not(Plain),
    Is(Plain, Plain),
    /// Begins with a combinator.
    Has(Plain),
    /// `:nth-child(n of S)`: this place, from the start or the end.
    Nth(i32, bool, Plain),
}

impl Plain {
    fn write(&self, out: &mut String, relative: bool) {
        for (index, (combinator, ask)) in self.0.iter().enumerate() {
            if index > 0 || relative {
                out.push(*combinator);
            }
            match ask {
                Ask::Name(name) => out.push_str(name),
                Ask::Not(inner) => {
                    out.push_str(":not(");
                    inner.write(out, false);
                    out.push(')');
                }
                Ask::Is(a, b) => {
                    out.push_str(":is(");
                    a.write(out, false);
                    out.push(',');
                    b.write(out, false);
                    out.push(')');
                }
                Ask::Has(inner) => {
                    out.push_str(":has(");
                    inner.write(out, true);
                    out.push(')');
                }
                Ask::Nth(n, from_end, of) => {
                    let name = if *from_end {
                        "nth-last-child"
                    } else {
                        "nth-child"
                    };
                    let _ = write!(out, ":{name}({n} of ");
                    of.write(out, false);
                    out.push(')');
                }
            }
        }
    }

    /// Whether the compounds up to `at` match, with that one at `node`.
    fn matches(&self, at: usize, node: Node<'_>, anchor: Option<Node<'_>>) -> bool {
        let Some((combinator, ask)) = self.0.get(at) else {
            return false;
        };
        if !ask.matches(node) {
            return false;
        }
        let parents = || std::iter::successors(node.parent(), Element::parent);
        let before = || std::iter::successors(node.previous(), Element::previous);
        let left: Vec<Node<'_>> = match combinator {
            ' ' => parents().collect(),
            '>' => parents().take(1).collect(),
            '+' => before().take(1).collect(),
            _ => before().collect(),
        };
        match at.checked_sub(1) {
            Some(at) => left.into_iter().any(|node| self.matches(at, node, anchor)),
            None => anchor.is_none_or(|anchor| left.contains(&anchor)),
        }
    }

    fn matches_all(&self, node: Node<'_>) -> bool {
        self.matches(self.0.len().saturating_sub(1), node, None)
    }
}

impl Ask {
    fn matches(&self, node: Node<'_>) -> bool {
        match self {
            Self::Name(name) => *name == "*" || node.name() == *name,
            Self::Not(inner) => !inner.matches_all(node),
            Self::Is(a, b) => a.matches_all(node) || b.matches_all(node),
            Self::Has(inner) => (0..node.0.0.len()).any(|other| {
                inner.matches(
                    inner.0.len().saturating_sub(1),
                    Node(node.0, other),
                    Some(node),
                )
            }),
            Self::Nth(n, from_end, of) => {
                let step = if *from_end {
                    Element::next
                } else {
                    Element::previous
                };
                let before = std::iter::successors(step(&node), step);
                let count = before.filter(|e| of.matches_all(*e)).count();
                of.matches_all(node)
                    && i32::try_from(count).is_ok_and(|c| c.checked_add(1) == Some(*n))
            }
        }
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u64::try_from(limit)
            .ok()
            .and_then(|limit| self.0.checked_rem(limit))
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0)
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> Option<T> {
        of.get(self.below(of.len())).copied()
    }

    fn selector(&mut self, depth: usize, in_has: bool) -> Plain {
        let length = self.below(4).saturating_add(1);
        let compound = |random: &mut Self| {
            let combinator = random.pick(&[' ', ' ', '>', '+', '~']).unwrap_or(' ');
            let inner = depth.saturating_sub(1);
            let ask = match random.below(if depth == 0 { 4 } else { 9 }) {
                0..4 => Ask::Name(random.pick(&["a", "b", "c", "*"]).unwrap_or("*")),
                4 => Ask::Not(random.selector(inner, in_has)),
                5 => Ask::Is(
                    random.selector(inner, in_has),
                    random.selector(inner, in_has),
                ),
                6 => {
                    let place = i32::try_from(random.below(3))
                        .unwrap_or(0)
                        .saturating_add(1);
                    Ask::Nth(place, random.below(2) == 0, random.selector(inner, in_has))
                }
                _ if in_has => Ask::Name("*"),
                _ => Ask::Has(random.selector(inner, true)),
            };
            (combinator, ask)
        };
        Plain((0..length).map(|_| compound(self)).collect())
    }
}

#[test]
fn as_a_matcher_that_tries_everything() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut matched = 0_usize;
    for _ in 0..3000 {
        let mut tree = Tree(vec![(None, "a")]);
        for node in 1..random.below(14).saturating_add(2) {
            let name = random.pick(&["a", "b", "c"]).unwrap_or("a");
            // Near the end, so that trees get deep.
            let back = random.below(3).saturating_add(1);
            tree.0.push((Some(node.saturating_sub(back)), name));
        }
        let selector = random.selector(2, false);
        let mut text = String::new();
        selector.write(&mut text, false);
        let list = SelectorList::parse(&Source::new(&text).values());
        let list = list.unwrap_or_else(|| panic!("{text} is valid"));
        let mut context = Context::new(u64::MAX);
        for node in 0..tree.0.len() {
            let node = Node(&tree, node);
            let expected = selector.matches_all(node);
            assert_eq!(
                list.matches(node, &mut context),
                expected,
                "{text} at {} in {:?}",
                node.1,
                tree.0
            );
            matched = matched.saturating_add(usize::from(expected));
        }
    }
    // Otherwise this proves little.
    assert!(matched > 3000, "only {matched}");
}

#[test]
fn a_budget_ends_all_work() {
    let tree = Tree((0..2000_usize).map(|n| (n.checked_sub(1), "a")).collect());
    let list = SelectorList::parse(&Source::new("a:has(a b)").values()).expect("valid");
    let mut context = Context::new(10_000);
    // Each looks through all that is in it.
    assert!(!(0..2000).any(|node| list.matches(Node(&tree, node), &mut context)));
    assert!(context.is_exhausted());
}
