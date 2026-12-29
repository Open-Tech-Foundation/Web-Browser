use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use otf_browser_css::{
    Context, Device, FontSizes, PseudoElement, Source, Span, Specificity, Units, Values,
};

use crate::declaration::{Declared, Declaring, Keyword, Target};
use crate::element::ElementRef;
use crate::property::{Computed, FontStyle, INITIAL, Longhand, Property, Recent};
use crate::rules::Rules;
use crate::sheet::{Attribute, Origin};
use crate::shorthand::Piece;
use crate::values::{
    BorderStyle, Color, Display, Float, LineHeight, Outside, Overflow, Pixels, Position, Reader,
    TextAlign, TextAlignLast, TextDirection,
};

/// How many custom properties may each need the one before. One that needs more has
/// no value.
const MAX_CHAIN: usize = 200;

/// How much memory the styles of all elements may take, in bytes, as far as it is counted.
const MAX_MEMORY: usize = 512 << 20;

/// About how much each token of a value takes that is kept.
const TOKEN_MEMORY: usize = 96;

/// The work of an element that no rule is for, and of a rule that matches one, if a
/// question to an element is 1.
const ELEMENT_WORK: usize = 200;
const MATCH_WORK: usize = 16;
/// The same for each declaration in it.
const DECLARATION_WORK: usize = 16;
/// The same for reading a token of a value.
const TOKEN_WORK: u64 = 8;

/// The page asks for more than it may.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitReached {
    /// More work than was given.
    Work,
    /// The styles take more than 512 MiB of memory.
    Memory,
}

impl fmt::Display for LimitReached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Work => "the style sheets need too much work",
            Self::Memory => "the styles of the page need too much memory",
        })
    }
}

impl std::error::Error for LimitReached {}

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

    fn all_of(source: Arc<Source>) -> Self {
        let span = source.span(&source.values());
        Self { source, span }
    }
}

/// The custom properties of an element, by name. Those without a value are not here.
pub type CustomProperties = Arc<BTreeMap<Arc<str>, Value>>;

/// The style of an element, or of a pseudo-element.
#[derive(Clone, Debug, Default)]
pub struct Style {
    /// The values of all properties.
    pub computed: Computed,
    /// The custom properties, those of the parent included.
    pub custom: CustomProperties,
    /// The pseudo-elements that some rule is for.
    pub pseudo_elements: Vec<(PseudoElement, Self)>,
    /// Whether the boxes in it are the items of a flexbox or grid, which can also be
    /// around it, if it has no box itself.
    has_items: bool,
}

/// Tells the sizes of the first font of a style. The height of a line is that of `normal`.
pub type MeasureFont<'s> = dyn Fn(&FontStyle) -> FontSizes + 's;

/// What fonts measure, or nothing but what their size tells.
#[derive(Clone, Copy)]
struct Measure<'s>(Option<&'s MeasureFont<'s>>);

impl fmt::Debug for Measure<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Measure").field(&self.0.is_some()).finish()
    }
}

impl Measure<'_> {
    fn sizes(self, font: &FontStyle) -> FontSizes {
        let sizes = match self.0 {
            Some(measure) => measure(font),
            None => FontSizes::assumed(font.size.0),
        };
        let line_height = match font.line_height {
            LineHeight::Normal => sizes.line_height,
            LineHeight::Number(number) => number * sizes.size,
            LineHeight::Length(length) => length,
        };
        FontSizes {
            line_height,
            ..sizes
        }
    }
}

/// Decides which rules win, for one element after another.
#[derive(Debug)]
pub struct Cascade<'s, 'p> {
    rules: &'s Rules<'s>,
    context: Context<'s, ElementRef<'p>>,
    /// The font of the root element, once that is known.
    root_font: FontSizes,
    measure: Measure<'s>,
    work: u64,
    /// How many bytes the styles may still take.
    memory: usize,
    recent: Recent,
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
            root_font: Measure(None).sizes(&INITIAL.font),
            measure: Measure(None),
            work: budget,
            memory: MAX_MEMORY,
            recent: Recent::default(),
        }
    }

    /// Takes the sizes that `ex`, `ch` and the like are relative to from real fonts.
    /// Without this they are assumed.
    #[must_use]
    pub fn with_fonts(mut self, measure: &'s MeasureFont<'s>) -> Self {
        self.measure = Measure(Some(measure));
        self.root_font = self.measure.sizes(&INITIAL.font);
        self
    }

    /// The style of an element, given that of its parent. The root element, which has
    /// none, must be the first.
    ///
    /// # Errors
    ///
    /// If the budget is used up, or the styles take too much memory.
    pub fn style(
        &mut self,
        element: ElementRef<'p>,
        parent: Option<&Style>,
    ) -> Result<Style, LimitReached> {
        // The highest specificity of each rule, for the element and each part of it.
        let mut found: BTreeMap<(Option<PseudoElement>, usize), Specificity> = BTreeMap::new();
        let before = self.context.left();
        self.spend(ELEMENT_WORK)?;
        for entry in self.rules.candidates(element) {
            if entry.selector.matches(element, &mut self.context) {
                let pseudo = entry.selector.pseudo_element();
                let specificity = found.entry((pseudo, entry.rule)).or_default();
                *specificity = entry.selector.specificity().max(*specificity);
                self.spend(MATCH_WORK)?;
            }
            self.spend(1)?;
        }
        if self.context.is_exhausted() {
            return Err(LimitReached::Work);
        }
        let asked = before.saturating_sub(self.context.left());
        self.spend(usize::try_from(asked).unwrap_or(usize::MAX))?;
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
        let mut style = self.decide(&own, parent)?;
        for (pseudo, matched) in groups {
            if let Some(pseudo) = pseudo {
                let part = self.decide(&matched, Some(&style))?;
                style.pseudo_elements.push((pseudo, part));
            }
        }
        Ok(style)
    }

    fn spend(&mut self, steps: usize) -> Result<(), LimitReached> {
        let steps = u64::try_from(steps).unwrap_or(u64::MAX);
        self.work = self.work.checked_sub(steps).ok_or(LimitReached::Work)?;
        Ok(())
    }

    /// Finds which declaration wins for each property. The rules must be in order of
    /// appearance.
    fn decide(
        &mut self,
        matched: &[Matched<'_>],
        parent: Option<&Style>,
    ) -> Result<Style, LimitReached> {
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
        let mut longhands: BTreeMap<Longhand, Vec<Place>> = BTreeMap::new();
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
                    Target::Property(longhand) => {
                        longhands.entry(*longhand).or_default().push((at, index));
                    }
                    Target::Custom(name) => custom.entry(name).or_default().push((at, index)),
                    Target::All => candidates.all.push((at, index)),
                }
            }
        }
        self.spend(count.saturating_mul(DECLARATION_WORK))?;
        let nothing = CustomProperties::default();
        let inherited = parent.map_or(&nothing, |parent| &parent.custom);
        let mut variables = Variables {
            candidates: &candidates,
            places: &custom,
            inherited,
            known: BTreeMap::new(),
            open: Vec::new(),
            cycle: usize::MAX,
            left: self.work,
            memory: self.memory,
        };
        let mut builder = Builder::new(parent, self.root_font, self.measure, &self.rules.device);

        // First the direction, which tells what the logical properties are.
        let direction = Longhand::same(Property::Direction);
        if let Some(places) = longhands.remove(&direction) {
            builder.set(Property::Direction, &variables.winner(&places, &[]));
        }
        let direction = builder.computed.direction.direction;
        let mut properties: BTreeMap<Property, Vec<Place>> = BTreeMap::new();
        for (longhand, places) in longhands {
            let all = properties.entry(longhand.property(direction)).or_default();
            all.extend(places);
            all.sort_unstable();
        }
        if !candidates.all.is_empty() {
            for property in Property::ALL {
                if !property.is_beyond_all() {
                    properties.entry(*property).or_default();
                }
            }
        }
        for (property, places) in &properties {
            let all = if property.is_beyond_all() {
                &[][..]
            } else {
                &candidates.all
            };
            let winner = variables.winner(places, all);
            if let Winner::Value(value) = &winner {
                variables.spend(&value.values());
            }
            builder.set(*property, &winner);
        }
        for name in custom.keys() {
            variables.get(name);
        }
        let Variables {
            known,
            left,
            memory,
            ..
        } = variables;
        if memory == 0 {
            return Err(LimitReached::Memory);
        }
        let tokens = self.work.saturating_sub(left) / TOKEN_WORK;
        self.work = left;
        let decided = properties.len().saturating_add(known.len());
        self.spend(decided.saturating_mul(DECLARATION_WORK))?;
        let mut custom = Arc::clone(inherited);
        let mut kept = 0;
        if !known.is_empty() {
            // Each name with its value, and the tokens of those that were made here.
            kept = inherited.len().saturating_add(known.len());
            self.spend(inherited.len())?;
            let all = Arc::make_mut(&mut custom);
            for (name, value) in known {
                match value {
                    Some(value) => all.insert(name, value),
                    None => all.remove(&name),
                };
            }
        }
        if parent.is_none() {
            self.root_font = self.measure.sizes(&builder.computed.font);
        }
        let (mut computed, has_items) = builder.finish();
        let fresh = computed.share(&mut self.recent);
        if fresh > 0 || kept > 0 {
            kept = kept.saturating_add(usize::try_from(tokens).unwrap_or(usize::MAX));
        }
        let memory = kept
            .saturating_mul(TOKEN_MEMORY)
            .saturating_add(fresh)
            .saturating_add(size_of::<Style>());
        let left = self.memory.checked_sub(memory);
        self.memory = left.ok_or(LimitReached::Memory)?;
        Ok(Style {
            computed,
            custom,
            pseudo_elements: Vec::new(),
            has_items,
        })
    }
}

/// Computes the values of an element. They must be set in the order of the properties,
/// since lengths depend on the font.
struct Builder<'b> {
    parent: Option<&'b Style>,
    computed: Computed,
    measure: Measure<'b>,
    reader: Reader,
    /// Whether the size of the font is known, and then its other properties.
    knows_size: bool,
    knows_font: bool,
}

impl<'b> Builder<'b> {
    fn new(
        parent: Option<&'b Style>,
        root_font: FontSizes,
        measure: Measure<'b>,
        device: &Device,
    ) -> Self {
        let inherited = parent.map_or(&*INITIAL, |parent| &parent.computed);
        Self {
            parent,
            computed: Computed::inherit(inherited),
            measure,
            reader: Reader {
                units: Units {
                    font: measure.sizes(&inherited.font),
                    root_font,
                    ..device.units
                },
                parent_size: inherited.font.size.0,
                parent_weight: inherited.font.weight.0,
                pixel_ratio: device.pixel_ratio,
            },
            knows_size: false,
            knows_font: false,
        }
    }

    fn set(&mut self, property: Property, winner: &Winner) {
        if !self.knows_size && property > Property::FontSize {
            self.knows_size = true;
            // The height of a line is still that of the parent, for `line-height: 1lh`.
            self.reader.units.font = FontSizes {
                line_height: self.reader.units.font.line_height,
                ..self.measure.sizes(&self.computed.font)
            };
            self.set_root_font();
        }
        if !self.knows_font && !property.is_of_font() && property > Property::FontSize {
            self.knows_font = true;
            self.reader.units.font = self.measure.sizes(&self.computed.font);
            self.set_root_font();
        }
        let from_parent = match winner {
            Winner::Value(value) => {
                let values = value.values();
                let is_valid = self.computed.set(property, &values, &self.reader).is_some();
                // The colour of the text cannot be that of the text itself.
                let is_itself =
                    property == Property::Color && self.computed.text.color == Color::Current;
                if is_valid && !is_itself {
                    return;
                }
                property.is_inherited()
            }
            Winner::Inherit => true,
            Winner::Initial => false,
            Winner::Unset | Winner::Invalid => property.is_inherited(),
        };
        let from = self.parent.filter(|_| from_parent);
        let from = from.map_or(&*INITIAL, |parent| &parent.computed);
        self.computed.copy(property, from);
    }

    fn set_root_font(&mut self) {
        if self.parent.is_none() {
            self.reader.units.root_font = self.reader.units.font;
        }
    }

    /// Brings values in line that depend on each other. Also tells whether what is in
    /// the element are items.
    fn finish(mut self) -> (Computed, bool) {
        let boxes = &self.computed.boxes;
        let is_positioned = matches!(boxes.position, Position::Absolute | Position::Fixed);
        let mut display = boxes.display;
        let is_item = self.parent.is_some_and(|parent| parent.has_items);
        if self.parent.is_none() && display == Display::Contents {
            display = Display::BLOCK;
        }
        if is_positioned || is_item || self.parent.is_none() || boxes.float != Float::None {
            display = display.as_block();
        }
        let is_inline = matches!(
            boxes.display,
            Display::Box {
                outside: Outside::Inline,
                ..
            }
        );
        self.computed.was_inline = is_positioned && is_inline;
        let boxes = &self.computed.boxes;
        let float = if is_positioned {
            Float::None
        } else {
            boxes.float
        };
        // Nothing is seen beyond the box on one side if the other scrolls.
        let (mut x, mut y) = (boxes.overflow_x, boxes.overflow_y);
        let scrolls = |overflow| !matches!(overflow, Overflow::Visible | Overflow::Clip);
        if scrolls(x) || scrolls(y) {
            for overflow in [&mut x, &mut y] {
                *overflow = match *overflow {
                    Overflow::Visible => Overflow::Auto,
                    other => other,
                };
            }
        }
        if (display, float, x, y)
            != (
                boxes.display,
                boxes.float,
                boxes.overflow_x,
                boxes.overflow_y,
            )
        {
            let boxes = Arc::make_mut(&mut self.computed.boxes);
            boxes.display = display;
            boxes.float = float;
            boxes.overflow_x = x;
            boxes.overflow_y = y;
        }

        // A border without a line has no width.
        let border = &self.computed.border;
        let is_none = |style| matches!(style, BorderStyle::None | BorderStyle::Hidden);
        let sides = [
            (border.top_style, border.top_width),
            (border.right_style, border.right_width),
            (border.bottom_style, border.bottom_width),
            (border.left_style, border.left_width),
        ];
        let widths = sides.map(|(style, width)| if is_none(style) { Pixels(0.0) } else { width });
        if widths != sides.map(|(_, width)| width) {
            let border = Arc::make_mut(&mut self.computed.border);
            [
                border.top_width,
                border.right_width,
                border.bottom_width,
                border.left_width,
            ] = widths;
        }

        self.match_parent();

        let has_items = display.has_items() || display == Display::Contents && is_item;
        (self.computed, has_items)
    }

    /// `match-parent`: as the parent, whose sides are real ones now.
    fn match_parent(&mut self) {
        let text = &self.computed.text;
        let is_last = text.align_last == TextAlignLast::MatchParent;
        if text.align == TextAlign::MatchParent || is_last {
            let parent = self.parent.map_or(&*INITIAL, |parent| &parent.computed);
            let is_ltr = parent.direction.direction == TextDirection::Ltr;
            let text = Arc::make_mut(&mut self.computed.text);
            if text.align == TextAlign::MatchParent {
                text.align = match (parent.text.align, is_ltr) {
                    (TextAlign::Start, true) | (TextAlign::End, false) => TextAlign::Left,
                    (TextAlign::Start, false) | (TextAlign::End, true) => TextAlign::Right,
                    (align, _) => align,
                };
            }
            if is_last {
                text.align_last = match (parent.text.align_last, is_ltr) {
                    (TextAlignLast::Start, true) | (TextAlignLast::End, false) => {
                        TextAlignLast::Left
                    }
                    (TextAlignLast::Start, false) | (TextAlignLast::End, true) => {
                        TextAlignLast::Right
                    }
                    (align, _) => align,
                };
            }
        }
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

impl Winner {
    /// The value that a shorthand means without its being written.
    fn meant(text: &str) -> Self {
        if text == "initial" {
            return Self::Initial;
        }
        Self::Value(Value::all_of(Arc::new(Source::new(text))))
    }
}

impl Value {
    /// The part of it that is for the property of a declaration, if that was written
    /// as a shorthand.
    fn part_for(self, declared: &Declared) -> Winner {
        let (Declaring::PartOf(shorthand, _), Target::Property(longhand)) =
            (&declared.value, &declared.target)
        else {
            return Winner::Value(self);
        };
        let pieces = shorthand.expand(&self.values()).unwrap_or_default();
        let piece = pieces.into_iter().find(|(other, _)| other == longhand);
        match piece {
            Some((_, Piece::Written(values))) => {
                let span = self.source.span(&values);
                Winner::Value(Self {
                    source: self.source,
                    span,
                })
            }
            Some((_, Piece::Meant(text))) => Winner::meant(text),
            Some((_, Piece::Made(made))) => Winner::Value(Self::all_of(made)),
            None => Winner::Invalid,
        }
    }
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
    /// How much work may still be done.
    left: u64,
    /// How many bytes the values that are made may still take.
    memory: usize,
}

impl Variables<'_, '_> {
    /// Counts the work of reading a value.
    fn spend(&mut self, values: &Values<'_>) {
        let count = u64::try_from(values.count_tokens()).unwrap_or(u64::MAX);
        self.left = self.left.saturating_sub(count.saturating_mul(TOKEN_WORK));
    }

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
        // All of these were just looked through.
        let steps = u64::try_from(at).unwrap_or(u64::MAX);
        self.left = self.left.saturating_sub(steps.saturating_mul(2));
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
            let span = match &declared.value {
                Declaring::Written(span) | Declaring::PartOf(_, span) => *span,
                Declaring::Meant(text) => return Winner::meant(text),
                Declaring::Made(made) => return Winner::Value(Value::all_of(Arc::clone(made))),
            };
            let mut value = Value {
                source: Arc::clone(rule.source),
                span,
            };
            if declared.has_variables {
                if self.left == 0 || self.memory == 0 {
                    return Winner::Invalid;
                }
                let substituted = value
                    .values()
                    .substitute(&mut |name| self.get(name).map(|value| (value.source, value.span)));
                let Some(source) = substituted else {
                    return Winner::Invalid;
                };
                value = Value::all_of(Arc::new(source));
                let made = value.values().count_tokens().saturating_mul(TOKEN_MEMORY);
                self.memory = self.memory.saturating_sub(made);
                self.spend(&value.values());
            }
            match Keyword::read(&value.values()) {
                // `all` can only be a keyword.
                None if declared.target == Target::All => return Winner::Unset,
                None => return value.part_for(declared),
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
