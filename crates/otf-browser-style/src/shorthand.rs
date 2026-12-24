use std::collections::HashMap;
use std::sync::LazyLock;

use otf_browser_css::{TokenKind, Value, Values};

use crate::property::{Longhand, Property as P, inline};
use crate::values::stretch_word;

static SHORTHANDS: LazyLock<Vec<&'static Entry>> =
    LazyLock::new(|| LISTS.iter().copied().flatten().collect());

static BY_NAME: LazyLock<HashMap<&'static str, usize>> = LazyLock::new(|| {
    let all = SHORTHANDS.iter().enumerate();
    all.map(|(index, entry)| (entry.name, index)).collect()
});

/// A property that stands for others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shorthand(usize);

/// What a shorthand gives to one of its properties.
#[derive(Clone, Debug)]
pub(crate) enum Piece<'a> {
    /// Some of what was written.
    Written(Values<'a>),
    /// What is meant without being written.
    Meant(&'static str),
}

const INITIAL: Piece<'static> = Piece::Meant("initial");

/// How the values of a shorthand are given to its properties.
enum Way {
    /// One to four: top, right, bottom and left.
    Sides,
    /// One or two.
    Pair,
    /// Each at most once, in any order.
    AnyOrder,
    /// One or two, which can be more than one word each.
    Place,
    /// By a function.
    Own(for<'a> fn(&Values<'a>) -> Option<Vec<Piece<'a>>>),
}

struct Entry {
    name: &'static str,
    way: Way,
    /// The properties. Those that always have the same value are together.
    slots: &'static [&'static [Longhand]],
}

impl Shorthand {
    /// The shorthand of this name.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        let name = if name == "grid-gap" { "gap" } else { &name };
        BY_NAME.get(name).copied().map(Self)
    }

    pub(crate) fn longhands(self) -> impl Iterator<Item = Longhand> {
        let slots = SHORTHANDS.get(self.0).map_or(&[][..], |entry| entry.slots);
        slots.iter().copied().flatten().copied()
    }

    /// Divides a value among the properties. `None` if it is not valid.
    pub(crate) fn expand<'a>(self, values: &Values<'a>) -> Option<Vec<(Longhand, Piece<'a>)>> {
        let entry = SHORTHANDS.get(self.0)?;
        let first = |slot: usize| entry.slots.get(slot)?.first().map(|longhand| longhand.ltr);
        let pieces = match &entry.way {
            Way::Sides => {
                let all = items(values, 4)?;
                let top = all.first()?;
                let right = all.get(1).unwrap_or(top);
                let bottom = all.get(2).unwrap_or(top);
                let left = all.get(3).unwrap_or(right);
                [top, right, bottom, left].map(written).into()
            }
            Way::Pair => {
                let all = items(values, 2)?;
                let start = all.first()?;
                [start, all.get(1).unwrap_or(start)].map(written).into()
            }
            Way::AnyOrder => {
                let slots = entry.slots.iter().map(|slot| slot.first());
                let properties: Option<Vec<P>> = slots.map(|one| Some(one?.ltr)).collect();
                any_order(values, &properties?)?
            }
            Way::Place => place(values, first(0)?, first(1)?)?,
            Way::Own(read) => read(values)?,
        };
        let mut result = Vec::new();
        for (slot, piece) in entry.slots.iter().zip(pieces) {
            // What the ways above did not look at.
            if let (Piece::Written(values), Some(longhand)) = (&piece, slot.first())
                && !longhand.ltr.accepts(values)
            {
                return None;
            }
            result.extend(slot.iter().map(|longhand| (*longhand, piece.clone())));
        }
        Some(result)
    }
}

fn written<'a>(values: &Values<'a>) -> Piece<'a> {
    Piece::Written(values.clone())
}

/// The values one by one, if there are any and not too many.
fn items<'a>(values: &Values<'a>, most: usize) -> Option<Vec<Values<'a>>> {
    let mut rest = values.clone();
    let mut items = Vec::new();
    while let Some(item) = rest.take_one().filter(|item| !item.is_empty()) {
        if items.len() >= most {
            return None;
        }
        items.push(item);
        rest.skip_whitespace();
    }
    (!items.is_empty()).then_some(items)
}

/// Gives each value to the first of the properties that takes it and has none yet.
fn any_order<'a>(values: &Values<'a>, properties: &[P]) -> Option<Vec<Piece<'a>>> {
    let mut pieces: Vec<Option<Piece<'a>>> = vec![None; properties.len()];
    for item in items(values, properties.len())? {
        let mut slots = properties.iter().zip(&mut pieces);
        let (_, piece) =
            slots.find(|(property, piece)| piece.is_none() && property.accepts(&item))?;
        *piece = Some(Piece::Written(item));
    }
    let or_initial = |piece: Option<Piece<'a>>| piece.unwrap_or(INITIAL);
    Some(pieces.into_iter().map(or_initial).collect())
}

/// `auto` is only for `baseline-source` itself.
fn vertical_align<'a>(values: &Values<'a>) -> Option<Vec<Piece<'a>>> {
    let is_auto = |item: &Values<'_>| {
        item.as_word()
            .is_some_and(|w| w.eq_ignore_ascii_case("auto"))
    };
    if items(values, 3)?.iter().any(is_auto) {
        return None;
    }
    any_order(
        values,
        &[P::BaselineSource, P::AlignmentBaseline, P::BaselineShift],
    )
}

/// Divides at each place there can be, until both parts are valid.
fn place<'a>(values: &Values<'a>, align: P, justify: P) -> Option<Vec<Piece<'a>>> {
    let count = items(values, 4)?.len();
    for first in 1..=count {
        let (start, end) = values.split_items(first);
        if !align.accepts(&start) {
            continue;
        }
        let end = if first < count { end } else { start.clone() };
        if justify.accepts(&end) {
            return Some(vec![Piece::Written(start), Piece::Written(end)]);
        }
        // Only the rows of a flexbox or grid have a line of text to go by.
        let is_baseline = start.clone().any(|value| {
            matches!(value, Value::Token(TokenKind::Ident(word)) if word.eq_ignore_ascii_case("baseline"))
        });
        if first == count && justify == P::JustifyContent && is_baseline {
            return Some(vec![Piece::Written(start), Piece::Meant("start")]);
        }
    }
    None
}

fn flex<'a>(values: &Values<'a>) -> Option<Vec<Piece<'a>>> {
    if values
        .as_word()
        .is_some_and(|word| word.eq_ignore_ascii_case("none"))
    {
        return Some(vec![
            Piece::Meant("0"),
            Piece::Meant("0"),
            Piece::Meant("auto"),
        ]);
    }
    let items = items(values, 3)?;
    let mut grow = None;
    let mut shrink = None;
    let mut basis = None;
    let mut was_number = false;
    for item in items {
        let is_number = P::FlexGrow.accepts(&item);
        // A `0` counts as a number until there are two of them.
        if is_number && grow.is_none() {
            grow = Some(Piece::Written(item));
        } else if is_number && was_number && shrink.is_none() {
            shrink = Some(Piece::Written(item));
        } else if basis.is_none() {
            basis = Some(Piece::Written(item));
        } else {
            return None;
        }
        was_number = is_number;
    }
    Some(vec![
        grow.unwrap_or(Piece::Meant("1")),
        shrink.unwrap_or(Piece::Meant("1")),
        basis.unwrap_or(Piece::Meant("0%")),
    ])
}

fn font<'a>(values: &Values<'a>) -> Option<Vec<Piece<'a>>> {
    let mut rest = values.clone();
    // Style, variant, weight and stretch, in any order.
    let mut found: [Option<Values<'a>>; 4] = [None, None, None, None];
    let mut words = 0_usize;
    while words < 4 {
        let mut next = rest.clone();
        let one = next.take_one()?;
        let is = |word: &str| one.as_word().is_some_and(|w| w.eq_ignore_ascii_case(word));
        if !is("normal") {
            let slot = if is("oblique") {
                // With its angle, if that comes next.
                let (both, after) = rest.split_items(2);
                if P::FontStyle.accepts(&both) {
                    next = after;
                    found.first_mut()?.replace(both).is_none().then_some(())?;
                    rest = next;
                    words = words.saturating_add(1);
                    continue;
                }
                0
            } else if P::FontStyle.accepts(&one) {
                0
            } else if is("small-caps") {
                1
            } else if P::FontWeight.accepts(&one) {
                2
            } else if one
                .as_word()
                .is_some_and(|word| stretch_word(word).is_some())
            {
                3
            } else {
                break;
            };
            found.get_mut(slot)?.replace(one).is_none().then_some(())?;
        }
        rest = next;
        words = words.saturating_add(1);
    }
    let size = rest.take_one()?;
    let mut after = rest.clone();
    after.skip_whitespace();
    let line_height = if after.eat(&TokenKind::Delim('/')) {
        rest = after;
        Piece::Written(rest.take_one()?)
    } else {
        INITIAL
    };
    rest.skip_whitespace();
    let mut pieces = vec![Piece::Written(size), line_height, Piece::Written(rest)];
    pieces.extend(found.map(|piece| piece.map_or(INITIAL, Piece::Written)));
    pieces.push(INITIAL);
    Some(pieces)
}

fn white_space<'a>(values: &Values<'a>) -> Option<Vec<Piece<'a>>> {
    let word = values.as_word()?.to_ascii_lowercase();
    let (collapse, wrap) = match word.as_str() {
        "normal" => ("collapse", "wrap"),
        "pre" => ("preserve", "nowrap"),
        "nowrap" => ("collapse", "nowrap"),
        "pre-wrap" => ("preserve", "wrap"),
        "break-spaces" => ("break-spaces", "wrap"),
        "pre-line" => ("preserve-breaks", "wrap"),
        _ => return None,
    };
    Some(vec![Piece::Meant(collapse), Piece::Meant(wrap)])
}

fn list_style<'a>(values: &Values<'a>) -> Option<Vec<Piece<'a>>> {
    let mut list_type = None;
    let mut position = None;
    let mut nones = 0_u8;
    for item in items(values, 3)? {
        if item
            .as_word()
            .is_some_and(|word| word.eq_ignore_ascii_case("none"))
        {
            nones = nones.saturating_add(1);
        } else if position.is_none() && P::ListStylePosition.accepts(&item) {
            position = Some(item);
        } else if list_type.is_none() {
            list_type = Some(item);
        } else {
            return None;
        }
    }
    // One is for the type, and one for the image, which we do not have yet.
    if nones > 1 && list_type.is_some() || nones > 2 {
        return None;
    }
    let or_none = if nones > 0 {
        Piece::Meant("none")
    } else {
        INITIAL
    };
    Some(vec![
        list_type.map_or(or_none, Piece::Written),
        position.map_or(INITIAL, Piece::Written),
    ])
}

const fn same(property: P) -> Longhand {
    Longhand::same(property)
}

macro_rules! sides {
    ($name:literal $top:ident $right:ident $bottom:ident $left:ident) => {
        Entry {
            name: $name,
            way: Way::Sides,
            slots: &[
                &[same(P::$top)],
                &[same(P::$right)],
                &[same(P::$bottom)],
                &[same(P::$left)],
            ],
        }
    };
}

macro_rules! logical {
    ($block:literal $top:ident $bottom:ident $inline:literal $left:ident $right:ident) => {
        [
            Entry {
                name: $block,
                way: Way::Pair,
                slots: &[&[same(P::$top)], &[same(P::$bottom)]],
            },
            Entry {
                name: $inline,
                way: Way::Pair,
                slots: &[
                    &[inline(P::$left, P::$right)],
                    &[inline(P::$left, P::$right).flipped()],
                ],
            },
        ]
    };
}

const fn any(name: &'static str, slots: &'static [&'static [Longhand]]) -> Entry {
    Entry {
        name,
        way: Way::AnyOrder,
        slots,
    }
}

const START: [Longhand; 3] = [
    inline(P::BorderLeftWidth, P::BorderRightWidth),
    inline(P::BorderLeftStyle, P::BorderRightStyle),
    inline(P::BorderLeftColor, P::BorderRightColor),
];
const END: [Longhand; 3] = [START[0].flipped(), START[1].flipped(), START[2].flipped()];

type OneSide = [&'static [Longhand]; 3];

const TOP: OneSide = [
    &[same(P::BorderTopWidth)],
    &[same(P::BorderTopStyle)],
    &[same(P::BorderTopColor)],
];
const RIGHT: OneSide = [
    &[same(P::BorderRightWidth)],
    &[same(P::BorderRightStyle)],
    &[same(P::BorderRightColor)],
];
const BOTTOM: OneSide = [
    &[same(P::BorderBottomWidth)],
    &[same(P::BorderBottomStyle)],
    &[same(P::BorderBottomColor)],
];
const LEFT: OneSide = [
    &[same(P::BorderLeftWidth)],
    &[same(P::BorderLeftStyle)],
    &[same(P::BorderLeftColor)],
];

const LISTS: [&[Entry]; 8] = [
    &[
        sides!("margin" MarginTop MarginRight MarginBottom MarginLeft),
        sides!("padding" PaddingTop PaddingRight PaddingBottom PaddingLeft),
        sides!("inset" Top Right Bottom Left),
        sides!("border-width" BorderTopWidth BorderRightWidth BorderBottomWidth BorderLeftWidth),
        sides!("border-style" BorderTopStyle BorderRightStyle BorderBottomStyle BorderLeftStyle),
        sides!("border-color" BorderTopColor BorderRightColor BorderBottomColor BorderLeftColor),
    ],
    &logical!("margin-block" MarginTop MarginBottom "margin-inline" MarginLeft MarginRight),
    &logical!("padding-block" PaddingTop PaddingBottom "padding-inline" PaddingLeft PaddingRight),
    &logical!("inset-block" Top Bottom "inset-inline" Left Right),
    &logical!("border-block-width" BorderTopWidth BorderBottomWidth
        "border-inline-width" BorderLeftWidth BorderRightWidth),
    &logical!("border-block-style" BorderTopStyle BorderBottomStyle
        "border-inline-style" BorderLeftStyle BorderRightStyle),
    &logical!("border-block-color" BorderTopColor BorderBottomColor
        "border-inline-color" BorderLeftColor BorderRightColor),
    &[
        any(
            "border",
            &[
                &[
                    same(P::BorderTopWidth),
                    same(P::BorderRightWidth),
                    same(P::BorderBottomWidth),
                    same(P::BorderLeftWidth),
                ],
                &[
                    same(P::BorderTopStyle),
                    same(P::BorderRightStyle),
                    same(P::BorderBottomStyle),
                    same(P::BorderLeftStyle),
                ],
                &[
                    same(P::BorderTopColor),
                    same(P::BorderRightColor),
                    same(P::BorderBottomColor),
                    same(P::BorderLeftColor),
                ],
            ],
        ),
        any(
            "border-block",
            &[
                &[same(P::BorderTopWidth), same(P::BorderBottomWidth)],
                &[same(P::BorderTopStyle), same(P::BorderBottomStyle)],
                &[same(P::BorderTopColor), same(P::BorderBottomColor)],
            ],
        ),
        any(
            "border-inline",
            &[
                &[same(P::BorderLeftWidth), same(P::BorderRightWidth)],
                &[same(P::BorderLeftStyle), same(P::BorderRightStyle)],
                &[same(P::BorderLeftColor), same(P::BorderRightColor)],
            ],
        ),
        any("border-top", &TOP),
        any("border-right", &RIGHT),
        any("border-bottom", &BOTTOM),
        any("border-left", &LEFT),
        any("border-block-start", &TOP),
        any("border-block-end", &BOTTOM),
        any(
            "border-inline-start",
            &[&[START[0]], &[START[1]], &[START[2]]],
        ),
        any("border-inline-end", &[&[END[0]], &[END[1]], &[END[2]]]),
        Entry {
            name: "overflow",
            way: Way::Pair,
            slots: &[&[same(P::OverflowX)], &[same(P::OverflowY)]],
        },
        Entry {
            name: "gap",
            way: Way::Pair,
            slots: &[&[same(P::RowGap)], &[same(P::ColumnGap)]],
        },
        any(
            "flex-flow",
            &[&[same(P::FlexDirection)], &[same(P::FlexWrap)]],
        ),
        Entry {
            name: "flex",
            way: Way::Own(flex),
            slots: &[
                &[same(P::FlexGrow)],
                &[same(P::FlexShrink)],
                &[same(P::FlexBasis)],
            ],
        },
        Entry {
            name: "place-content",
            way: Way::Place,
            slots: &[&[same(P::AlignContent)], &[same(P::JustifyContent)]],
        },
        Entry {
            name: "place-items",
            way: Way::Place,
            slots: &[&[same(P::AlignItems)], &[same(P::JustifyItems)]],
        },
        Entry {
            name: "place-self",
            way: Way::Place,
            slots: &[&[same(P::AlignSelf)], &[same(P::JustifySelf)]],
        },
        Entry {
            name: "vertical-align",
            way: Way::Own(vertical_align),
            slots: &[
                &[same(P::BaselineSource)],
                &[same(P::AlignmentBaseline)],
                &[same(P::BaselineShift)],
            ],
        },
        Entry {
            name: "white-space",
            way: Way::Own(white_space),
            slots: &[&[same(P::WhiteSpaceCollapse)], &[same(P::TextWrapMode)]],
        },
        any(
            "text-wrap",
            &[&[same(P::TextWrapMode)], &[same(P::TextWrapStyle)]],
        ),
        Entry {
            name: "list-style",
            way: Way::Own(list_style),
            slots: &[&[same(P::ListStyleType)], &[same(P::ListStylePosition)]],
        },
        Entry {
            name: "font",
            way: Way::Own(font),
            slots: &[
                &[same(P::FontSize)],
                &[same(P::LineHeight)],
                &[same(P::FontFamily)],
                &[same(P::FontStyle)],
                &[same(P::FontVariantCaps)],
                &[same(P::FontWeight)],
                &[same(P::FontStretch)],
                &[same(P::FontKerning)],
            ],
        },
    ],
];
