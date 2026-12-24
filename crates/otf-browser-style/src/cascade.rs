use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use otf_browser_css::{Context, PseudoElement, Source, Span, Specificity, Values};

use crate::declaration::{Declared, Keyword, Target};
use crate::element::ElementRef;
use crate::property::Property;
use crate::rules::Rules;
use crate::sheet::{Attribute, Origin};

/// How many custom properties may each need the one before. One that needs more has
/// no value.
const MAX_CHAIN: usize = 200;

/// The page asks for more work than it may.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkLimit;

impl fmt::Display for WorkLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the style sheets need too much work")
    }
}

impl std::error::Error for WorkLimit {}

/// A value, as part of what it was read from.
#[derive(Clone, Debug)]
pub struct Value {
    source: Arc<Source>,
    span: Span,
}

impl Value {
    /// What is in it.
    #[must_use]
    pub fn values(&self) -> Values<'_> {
        self.source.part(self.span)
    }

    fn whole(source: Source) -> Self {
        let span = source.span(&source.values());
        Self {
            source: Arc::new(source),
            span,
        }
    }
}

/// The custom properties of an element, by name. Those without a value are not here.
pub type CustomProperties = Arc<BTreeMap<Arc<str>, Value>>;

/// What the cascade says of a property.
#[derive(Clone, Debug)]
pub enum Cascaded {
    /// It has this value.
    Value(Value),
    /// It has the value that it has on the parent.
    Inherit,
    /// It has the initial value.
    Initial,
}

/// What the cascade says of an element, or a pseudo-element.
#[derive(Clone, Debug, Default)]
pub struct Style {
    /// Only what some rule says something of. The others are inherited, or not.
    pub properties: BTreeMap<Property, Cascaded>,
    /// Those of the parent included.
    pub custom: CustomProperties,
    /// The pseudo-elements that some rule is for.
    pub pseudo_elements: Vec<(PseudoElement, Self)>,
}

impl Style {
    /// What is so of a property, also if no rule says anything of it.
    #[must_use]
    pub fn property(&self, property: Property) -> Cascaded {
        self.properties
            .get(&property)
            .cloned()
            .unwrap_or_else(|| default(property))
    }
}

/// `unset`.
fn default(property: Property) -> Cascaded {
    if property.is_inherited() {
        Cascaded::Inherit
    } else {
        Cascaded::Initial
    }
}

/// Decides which rules win, for one element after another.
#[derive(Debug)]
pub struct Cascade<'s, 'p> {
    rules: &'s Rules<'s>,
    context: Context<'s, ElementRef<'p>>,
    work: u64,
}

/// A rule that matches, or a `style` attribute.
struct Matched<'m> {
    origin: Origin,
    is_attribute: bool,
    layer: usize,
    specificity: Specificity,
    source: &'m Arc<Source>,
    declarations: &'m [Declared],
}

/// The declarations of a rule that are `!important`, or those that are not.
#[derive(Clone, Copy)]
struct Level {
    matched: usize,
    important: bool,
}

/// The place of a declaration: its level, and which it is of the rule.
type Place = (usize, usize);

impl<'s, 'p> Cascade<'s, 'p> {
    /// Begins with a budget of about how many steps all elements together may take.
    #[must_use]
    pub fn new(rules: &'s Rules<'s>, budget: u64) -> Self {
        Self {
            rules,
            context: Context::new(budget),
            work: budget,
        }
    }

    /// The style of an element, given the custom properties of its parent.
    ///
    /// # Errors
    ///
    /// If the budget is used up.
    pub fn style(
        &mut self,
        element: ElementRef<'p>,
        inherited: &CustomProperties,
    ) -> Result<Style, WorkLimit> {
        // The highest specificity of each rule, for the element and each part of it.
        let mut found: BTreeMap<(Option<PseudoElement>, usize), Specificity> = BTreeMap::new();
        for entry in self.rules.candidates(element) {
            if entry.selector.matches(element, &mut self.context) {
                let pseudo = entry.selector.pseudo_element();
                let specificity = found.entry((pseudo, entry.rule)).or_default();
                *specificity = entry.selector.specificity().max(*specificity);
            }
            self.spend(1)?;
        }
        if self.context.is_exhausted() {
            return Err(WorkLimit);
        }
        let attribute = element.attribute("style").map(Attribute::new);
        let mut groups: BTreeMap<Option<PseudoElement>, Vec<Matched<'_>>> = BTreeMap::new();
        groups.entry(None).or_default();
        for ((pseudo, rule), specificity) in found {
            let Some(rule) = self.rules.rules.get(rule) else {
                continue;
            };
            groups.entry(pseudo).or_default().push(Matched {
                origin: rule.sheet.origin,
                is_attribute: false,
                layer: rule.layer,
                specificity,
                source: &rule.sheet.source,
                declarations: rule.declarations,
            });
        }
        if let (Some(attribute), Some(matched)) = (&attribute, groups.get_mut(&None)) {
            matched.push(Matched {
                origin: Origin::Author,
                is_attribute: true,
                layer: 0,
                specificity: Specificity::default(),
                source: &attribute.source,
                declarations: &attribute.declarations,
            });
        }
        // The element itself comes first.
        let mut groups = groups.into_iter();
        let own = groups
            .next()
            .map(|(_, matched)| matched)
            .unwrap_or_default();
        let mut style = self.decide(&own, inherited)?;
        for (pseudo, matched) in groups {
            if let Some(pseudo) = pseudo {
                let part = self.decide(&matched, &style.custom)?;
                style.pseudo_elements.push((pseudo, part));
            }
        }
        Ok(style)
    }

    fn spend(&mut self, steps: usize) -> Result<(), WorkLimit> {
        let steps = u64::try_from(steps).unwrap_or(u64::MAX);
        self.work = self.work.checked_sub(steps).ok_or(WorkLimit)?;
        Ok(())
    }

    /// Finds which declaration wins for each property. The rules must be in order of
    /// appearance.
    fn decide(
        &mut self,
        matched: &[Matched<'_>],
        inherited: &CustomProperties,
    ) -> Result<Style, WorkLimit> {
        let mut levels: Vec<Level> = [false, true]
            .into_iter()
            .flat_map(|important| {
                (0..matched.len()).map(move |matched| Level { matched, important })
            })
            .collect();
        levels.sort_by_key(|level| {
            let rule = matched.get(level.matched)?;
            let (origin, layer) = (rule.origin, rule.layer);
            // What is `!important` is the other way round.
            Some(if level.important {
                let attribute = (Some(Reverse(origin)), None, rule.is_attribute);
                (
                    true,
                    attribute,
                    (Some(Reverse(layer)), None),
                    rule.specificity,
                    level.matched,
                )
            } else {
                let attribute = (None, Some(origin), rule.is_attribute);
                (
                    false,
                    attribute,
                    (None, Some(layer)),
                    rule.specificity,
                    level.matched,
                )
            })
        });

        let mut candidates = Candidates {
            matched,
            levels,
            all: Vec::new(),
        };
        let mut properties: BTreeMap<Property, Vec<Place>> = BTreeMap::new();
        let mut custom: BTreeMap<&str, Vec<Place>> = BTreeMap::new();
        let mut count = 0_usize;
        for (at, level) in candidates.levels.iter().enumerate() {
            let declarations = matched
                .get(level.matched)
                .map_or(&[][..], |rule| rule.declarations);
            count = count.saturating_add(declarations.len());
            for (index, declared) in declarations.iter().enumerate() {
                if declared.important != level.important {
                    continue;
                }
                match &declared.target {
                    Target::Property(property) => {
                        properties.entry(*property).or_default().push((at, index));
                    }
                    Target::Custom(name) => custom.entry(name).or_default().push((at, index)),
                    Target::All => candidates.all.push((at, index)),
                }
            }
        }
        self.spend(count)?;
        if !candidates.all.is_empty() {
            for property in Property::all().filter(|property| !property.is_beyond_all()) {
                properties.entry(property).or_default();
            }
        }

        self.spend(properties.len())?;
        let mut variables = Variables {
            candidates: &candidates,
            places: &custom,
            inherited,
            known: BTreeMap::new(),
            open: Vec::new(),
            cycle: usize::MAX,
            left: self.work,
        };
        let mut style = Style::default();
        for (property, places) in &properties {
            let all = if property.is_beyond_all() {
                &[][..]
            } else {
                &candidates.all
            };
            let result = variables.winner(places, all);
            let result = match result {
                Winner::Value(value) => Cascaded::Value(value),
                Winner::Inherit => Cascaded::Inherit,
                Winner::Initial => Cascaded::Initial,
                Winner::Unset | Winner::Invalid => default(*property),
            };
            style.properties.insert(*property, result);
        }
        for name in custom.keys() {
            variables.get(name);
        }
        let Variables { known, left, .. } = variables;
        self.work = left;
        self.spend(1)?;
        style.custom = Arc::clone(inherited);
        if !known.is_empty() {
            self.spend(inherited.len())?;
            let all = Arc::make_mut(&mut style.custom);
            for (name, value) in known {
                match value {
                    Some(value) => all.insert(name, value),
                    None => all.remove(&name),
                };
            }
        }
        Ok(style)
    }
}

/// All that is declared for an element, sorted.
struct Candidates<'m> {
    matched: &'m [Matched<'m>],
    /// The last wins.
    levels: Vec<Level>,
    /// Where `all` is.
    all: Vec<Place>,
}

/// What the declarations for one property come to.
enum Winner {
    Value(Value),
    Inherit,
    Initial,
    Unset,
    /// A `var()` has no value.
    Invalid,
}

/// Which declarations still count, after some that say `revert` and the like.
#[derive(Default)]
struct Reverted {
    /// Only what is from before this origin.
    origin: Option<Origin>,
    /// The same, or from this one, from a layer before this and not `!important`.
    layer: Option<(Origin, usize)>,
    attribute: bool,
    rules: BTreeSet<usize>,
}

impl Reverted {
    fn allows(&self, level: Level, rule: &Matched<'_>) -> bool {
        let before_layer = |(origin, layer)| {
            rule.origin < origin
                || rule.origin == origin
                    && !level.important
                    && !rule.is_attribute
                    && rule.layer < layer
        };
        self.origin.is_none_or(|origin| rule.origin < origin)
            && self.layer.is_none_or(before_layer)
            && !(self.attribute && rule.is_attribute)
            && !self.rules.contains(&level.matched)
    }
}

/// Finds the values of custom properties when they are first needed.
struct Variables<'c, 'm> {
    candidates: &'c Candidates<'m>,
    places: &'c BTreeMap<&'m str, Vec<Place>>,
    inherited: &'c CustomProperties,
    known: BTreeMap<Arc<str>, Option<Value>>,
    /// Those that are being worked out, each for the one before.
    open: Vec<Arc<str>>,
    /// The first of those that the last one needs, if there is any. All from there on
    /// need themselves, and have no value.
    cycle: usize,
    /// How many tokens may still be made.
    left: u64,
}

impl Variables<'_, '_> {
    /// The value of a custom property, if it has one.
    fn get(&mut self, name: &str) -> Option<Value> {
        let Some(places) = self.places.get(name) else {
            return self.inherited.get(name).cloned();
        };
        if let Some(value) = self.known.get(name) {
            return value.clone();
        }
        if let Some(at) = self.open.iter().position(|open| **open == *name) {
            self.cycle = self.cycle.min(at);
            return None;
        }
        let at = self.open.len();
        if at >= MAX_CHAIN {
            return None;
        }
        let name: Arc<str> = name.into();
        self.open.push(Arc::clone(&name));
        let outer = std::mem::replace(&mut self.cycle, usize::MAX);
        let mut value = match self.winner(places, &[]) {
            Winner::Value(value) => Some(value),
            Winner::Inherit | Winner::Unset => self.inherited.get(&name).cloned(),
            Winner::Initial | Winner::Invalid => None,
        };
        self.open.pop();
        if self.cycle <= at {
            value = None;
        }
        // Those before are in it too only if it began before this one.
        let inner = Some(self.cycle).filter(|first| *first < at);
        self.cycle = inner.unwrap_or(usize::MAX).min(outer);
        self.known.insert(name, value.clone());
        value
    }

    /// What wins of the declarations at these places, and those of `all`. Both are
    /// in order.
    fn winner(&mut self, places: &[Place], all: &[Place]) -> Winner {
        let (mut places, mut all) = (places, all);
        let mut reverted = Reverted::default();
        loop {
            // The later of the last ones.
            let from = if places.last() >= all.last() {
                &mut places
            } else {
                &mut all
            };
            let Some(((at, index), before)) = from.split_last() else {
                return Winner::Unset;
            };
            *from = before;
            let Some(level) = self.candidates.levels.get(*at).copied() else {
                continue;
            };
            let Some(rule) = self.candidates.matched.get(level.matched) else {
                continue;
            };
            let Some(declared) = rule.declarations.get(*index) else {
                continue;
            };
            if !reverted.allows(level, rule) {
                continue;
            }
            let mut value = Value {
                source: Arc::clone(rule.source),
                span: declared.value,
            };
            if declared.has_variables {
                if self.left == 0 {
                    return Winner::Invalid;
                }
                let substituted = value
                    .values()
                    .substitute(&mut |name| self.get(name).map(|value| (value.source, value.span)));
                let Some(source) = substituted else {
                    return Winner::Invalid;
                };
                value = Value::whole(source);
                let count = u64::try_from(value.values().count_tokens()).unwrap_or(u64::MAX);
                self.left = self.left.saturating_sub(count);
            }
            match Keyword::read(&value.values()) {
                // `all` can only be a keyword.
                None if declared.target == Target::All => return Winner::Unset,
                None => return Winner::Value(value),
                Some(Keyword::Initial) => return Winner::Initial,
                Some(Keyword::Inherit) => return Winner::Inherit,
                Some(Keyword::Unset) => return Winner::Unset,
                Some(Keyword::Revert) => reverted.origin = Some(rule.origin),
                Some(Keyword::RevertLayer) if rule.is_attribute => reverted.attribute = true,
                Some(Keyword::RevertLayer) => reverted.layer = Some((rule.origin, rule.layer)),
                Some(Keyword::RevertRule) => {
                    reverted.rules.insert(level.matched);
                }
            }
        }
    }
}
