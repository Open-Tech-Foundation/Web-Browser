use std::fmt;

use otf_browser_css::Values;

use super::{LengthPercentage, Reader, eat_word, length_percentage, optional, word};

/// A kind of value that is one of some words.
pub(crate) trait Word: Sized {
    /// The value of this name.
    fn from_word(word: &str) -> Option<Self>;
}

/// Takes a word of this kind.
pub(crate) fn keyword<T: Word>(values: &mut Values<'_>, _: &Reader) -> Option<T> {
    T::from_word(word(values)?)
}

macro_rules! keywords {
    ($($(#[$meta:meta])* $name:ident { $($value:ident $word:literal,)* })*) => {$(
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $(#[doc = concat!("`", $word, "`")] $value,)*
        }

        impl Word for $name {
            fn from_word(word: &str) -> Option<Self> {
                $(if word.eq_ignore_ascii_case($word) {
                    return Some(Self::$value);
                })*
                None
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(match self { $(Self::$value => $word,)* })
            }
        }
    )*};
}

keywords! {
    /// The area of a box that a background is in.
    BackgroundBox { Border "border-box", Padding "padding-box", Content "content-box", }
    /// What a background image moves with.
    Attachment { Scroll "scroll", Fixed "fixed", Local "local", }
    /// How often an image is there: as often as it fits, with parts of it at the ends or with
    /// space between, or once.
    Tile { Repeat "repeat", Space "space", Round "round", None "no-repeat", }
    /// How far a radial gradient goes.
    Extent {
        ClosestSide "closest-side", ClosestCorner "closest-corner",
        FarthestSide "farthest-side", FarthestCorner "farthest-corner",
    }
    /// Which way text goes.
    TextDirection { Ltr "ltr", Rtl "rtl", }
    /// How text of both directions is mixed.
    UnicodeBidi {
        Normal "normal", Embed "embed", Isolate "isolate", Override "bidi-override",
        IsolateOverride "isolate-override", Plaintext "plaintext",
    }
    /// How a box is moved from its place.
    Position {
        Static "static", Relative "relative", Absolute "absolute", Sticky "sticky",
        Fixed "fixed",
    }
    /// To which side a box floats.
    Float {
        None "none", Left "left", Right "right", InlineStart "inline-start",
        InlineEnd "inline-end",
    }
    /// Which floating boxes a box goes below.
    Clear {
        None "none", Left "left", Right "right", Both "both", InlineStart "inline-start",
        InlineEnd "inline-end",
    }
    /// What `width` and `height` are of.
    BoxSizing { Content "content-box", Border "border-box", }
    /// What becomes of what does not fit in a box.
    Overflow {
        Visible "visible", Hidden "hidden", Clip "clip", Scroll "scroll", Auto "auto",
    }
    /// What the line of a border is like.
    BorderStyle {
        None "none", Hidden "hidden", Dotted "dotted", Dashed "dashed", Solid "solid",
        Double "double", Groove "groove", Ridge "ridge", Inset "inset", Outset "outset",
    }
    /// Whether an element is seen.
    Visibility { Visible "visible", Hidden "hidden", Collapse "collapse", }
    /// Whether the cells of a table share their borders.
    BorderCollapse { Separate "separate", Collapse "collapse", }
    /// On which side of its table a caption is.
    CaptionSide { Top "top", Bottom "bottom", }
    /// Whether cells without content are seen.
    EmptyCells { Show "show", Hide "hide", }
    /// What the columns of a table are as wide as.
    TableLayout { Auto "auto", Fixed "fixed", }
    /// Which way the items of a flexbox go.
    FlexDirection {
        Row "row", RowReverse "row-reverse", Column "column",
        ColumnReverse "column-reverse",
    }
    /// Whether the items of a flexbox go on in another line.
    FlexWrap { None "nowrap", Wrap "wrap", Reverse "wrap-reverse", }
    /// How text fills a line.
    TextAlign {
        Start "start", End "end", Left "left", Right "right", Center "center",
        Justify "justify", MatchParent "match-parent",
    }
    /// How text fills the last line.
    TextAlignLast {
        Auto "auto", Start "start", End "end", Left "left", Right "right",
        Center "center", Justify "justify", MatchParent "match-parent",
    }
    /// Where justified text gets wider.
    TextJustify {
        Auto "auto", None "none", InterWord "inter-word",
        InterCharacter "inter-character",
    }
    /// What becomes of white space.
    WhiteSpaceCollapse {
        Collapse "collapse", Preserve "preserve", PreserveBreaks "preserve-breaks",
        BreakSpaces "break-spaces",
    }
    /// Whether lines can be broken.
    TextWrapMode { Wrap "wrap", NoWrap "nowrap", }
    /// Which places to break lines at are best.
    TextWrapStyle {
        Auto "auto", Balance "balance", Stable "stable", Pretty "pretty",
    }
    /// Where words can be broken.
    WordBreak {
        Normal "normal", BreakAll "break-all", KeepAll "keep-all",
        BreakWord "break-word",
    }
    /// Whether a word that does not fit is broken.
    OverflowWrap { Normal "normal", BreakWord "break-word", Anywhere "anywhere", }
    /// How strict the rules of line breaking are.
    LineBreak {
        Auto "auto", Loose "loose", Normal "normal", Strict "strict",
        Anywhere "anywhere",
    }
    /// Whether words are divided.
    Hyphens { None "none", Manual "manual", Auto "auto", }
    /// Where the marker of a list item is.
    ListStylePosition { Outside "outside", Inside "inside", }
    /// Whether letters are moved closer to each other.
    FontKerning { Auto "auto", Normal "normal", None "none", }
    /// Which capital letters are small.
    FontVariantCaps {
        Normal "normal", SmallCaps "small-caps", AllSmallCaps "all-small-caps",
        PetiteCaps "petite-caps", AllPetiteCaps "all-petite-caps", Unicase "unicase",
        TitlingCaps "titling-caps",
    }
    /// Which line of a box is on that of its parent.
    AlignmentBaseline {
        Baseline "baseline", TextBottom "text-bottom", Alphabetic "alphabetic",
        Ideographic "ideographic", Middle "middle", Central "central",
        Mathematical "mathematical", Hanging "hanging", TextTop "text-top",
    }
    /// Which of its lines of text a box is aligned by.
    BaselineSource { Auto "auto", First "first", Last "last", }
    /// Where something is in the room there is.
    AlignTo {
        Auto "auto", Normal "normal", Stretch "stretch", Baseline "baseline",
        LastBaseline "last baseline", Center "center", Start "start", End "end",
        SelfStart "self-start", SelfEnd "self-end", FlowStart "flow-start",
        FlowEnd "flow-end", Left "left", Right "right", SpaceBetween "space-between",
        SpaceAround "space-around", SpaceEvenly "space-evenly",
    }
    /// What if there is not enough room.
    Overflowing {
        /* Never written: neither word is there. */
        Default "", Safe "safe", Unsafe "unsafe",
    }
}

/// Where something is, and what if there is not enough room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alignment {
    /// Where.
    pub to: AlignTo,
    /// What if there is not enough room.
    pub overflowing: Overflowing,
}

impl Alignment {
    /// `normal`
    pub const NORMAL: Self = Self {
        to: AlignTo::Normal,
        overflowing: Overflowing::Default,
    };
    /// `auto`
    pub const AUTO: Self = Self {
        to: AlignTo::Auto,
        overflowing: Overflowing::Default,
    };
}

impl fmt::Display for Alignment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.overflowing != Overflowing::Default {
            write!(f, "{} ", self.overflowing)?;
        }
        self.to.fmt(f)
    }
}

/// Reads an alignment that is one of some.
fn alignment(values: &mut Values<'_>, reader: &Reader, allowed: &[AlignTo]) -> Option<Alignment> {
    let overflowing = optional(values, reader, |values, reader| {
        keyword(values, reader).filter(|word| *word != Overflowing::Default)
    });
    let first = word(values)?;
    let to = if first.eq_ignore_ascii_case("last") {
        eat_word(values, "baseline").then_some(AlignTo::LastBaseline)?
    } else if first.eq_ignore_ascii_case("first") {
        eat_word(values, "baseline").then_some(AlignTo::Baseline)?
    } else if first.eq_ignore_ascii_case("flex-start") {
        AlignTo::FlowStart
    } else if first.eq_ignore_ascii_case("flex-end") {
        AlignTo::FlowEnd
    } else {
        AlignTo::from_word(first)?
    };
    let can_overflow = !matches!(
        to,
        AlignTo::Auto
            | AlignTo::Stretch
            | AlignTo::Baseline
            | AlignTo::LastBaseline
            | AlignTo::SpaceBetween
            | AlignTo::SpaceAround
            | AlignTo::SpaceEvenly
    ) && (to != AlignTo::Normal || allowed.contains(&AlignTo::SelfStart));
    if !allowed.contains(&to) || overflowing.is_some() && !can_overflow {
        return None;
    }
    Some(Alignment {
        to,
        overflowing: overflowing.unwrap_or(Overflowing::Default),
    })
}

const ITEMS: [AlignTo; 11] = [
    AlignTo::Normal,
    AlignTo::Stretch,
    AlignTo::Baseline,
    AlignTo::LastBaseline,
    AlignTo::Center,
    AlignTo::Start,
    AlignTo::End,
    AlignTo::SelfStart,
    AlignTo::SelfEnd,
    AlignTo::FlowStart,
    AlignTo::FlowEnd,
];

const CONTENT: [AlignTo; 10] = [
    AlignTo::Normal,
    AlignTo::Stretch,
    AlignTo::Center,
    AlignTo::Start,
    AlignTo::End,
    AlignTo::FlowStart,
    AlignTo::FlowEnd,
    AlignTo::SpaceBetween,
    AlignTo::SpaceAround,
    AlignTo::SpaceEvenly,
];

const BASELINES: [AlignTo; 2] = [AlignTo::Baseline, AlignTo::LastBaseline];
const SIDES: [AlignTo; 2] = [AlignTo::Left, AlignTo::Right];

pub(crate) fn align_items(values: &mut Values<'_>, reader: &Reader) -> Option<Alignment> {
    alignment(values, reader, &ITEMS)
}

pub(crate) fn align_self(values: &mut Values<'_>, reader: &Reader) -> Option<Alignment> {
    alignment(values, reader, &[&ITEMS[..], &[AlignTo::Auto]].concat())
}

pub(crate) fn justify_items(values: &mut Values<'_>, reader: &Reader) -> Option<Alignment> {
    alignment(values, reader, &[&ITEMS[..], &SIDES].concat())
}

pub(crate) fn justify_self(values: &mut Values<'_>, reader: &Reader) -> Option<Alignment> {
    alignment(
        values,
        reader,
        &[&ITEMS[..], &SIDES, &[AlignTo::Auto]].concat(),
    )
}

pub(crate) fn align_content(values: &mut Values<'_>, reader: &Reader) -> Option<Alignment> {
    alignment(values, reader, &[&CONTENT[..], &BASELINES].concat())
}

pub(crate) fn justify_content(values: &mut Values<'_>, reader: &Reader) -> Option<Alignment> {
    alignment(values, reader, &[&CONTENT[..], &SIDES].concat())
}

/// How far a box in a line is moved up.
#[derive(Clone, Debug, PartialEq)]
pub enum BaselineShift {
    /// By this. Percentages are of the height of the line.
    Length(LengthPercentage),
    /// Down, as an index.
    Sub,
    /// Up, as an exponent.
    Super,
    /// To the top of the line.
    Top,
    /// To the middle of the line.
    Center,
    /// To the bottom of the line.
    Bottom,
}

impl fmt::Display for BaselineShift {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Length(length) => return length.fmt(f),
            Self::Sub => "sub",
            Self::Super => "super",
            Self::Top => "top",
            Self::Center => "center",
            Self::Bottom => "bottom",
        })
    }
}

pub(crate) fn baseline_shift(values: &mut Values<'_>, reader: &Reader) -> Option<BaselineShift> {
    let one = values.take_one()?;
    let Some(word) = one.as_word() else {
        return length_percentage(&mut one.clone(), reader).map(BaselineShift::Length);
    };
    [
        ("sub", BaselineShift::Sub),
        ("super", BaselineShift::Super),
        ("top", BaselineShift::Top),
        ("center", BaselineShift::Center),
        ("bottom", BaselineShift::Bottom),
    ]
    .into_iter()
    .find(|(name, _)| word.eq_ignore_ascii_case(name))
    .map(|(_, shift)| shift)
}
