use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::{Arc, LazyLock};

use otf_browser_css::Values;

use crate::shorthand::Shorthand;
use crate::values::*;

macro_rules! properties {
    ($(
        $(#[$meta:meta])*
        $group:ident $struct:ident $is_inherited:literal {
            $($property:ident $name:literal $field:ident: $type:ty = $initial:expr, $read:expr;)*
        }
    )*) => {
        /// A property that is known here, and is neither a shorthand nor a logical one.
        ///
        /// They are in the order in which they are computed: those that others depend
        /// on come first.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Property {
            $($(#[doc = concat!("`", $name, "`")] $property,)*)*
        }

        impl Property {
            /// All of them.
            pub const ALL: &[Self] = &[$($(Self::$property,)*)*];

            /// Its name, in lower case.
            #[must_use]
            pub fn name(self) -> &'static str {
                match self { $($(Self::$property => $name,)*)* }
            }

            /// Whether an element without a value of its own has that of its parent,
            /// and not the initial one.
            #[must_use]
            pub fn is_inherited(self) -> bool {
                match self { $($(Self::$property)|* => $is_inherited,)* }
            }

            /// Whether these are a valid value of it.
            pub(crate) fn accepts(self, values: &Values<'_>) -> bool {
                let reader = Reader::any();
                match self {
                    $($(Self::$property => {
                        let read: Read<$type> = $read;
                        whole(values, &reader, read).is_some()
                    })*)*
                }
            }
        }

        $(
            $(#[$meta])*
            #[derive(Clone, Debug, PartialEq)]
            pub struct $struct {
                $(#[doc = concat!("`", $name, "`")] pub $field: $type,)*
            }

            impl Default for $struct {
                fn default() -> Self {
                    Self { $($field: $initial,)* }
                }
            }
        )*

        /// The value of every property of an element.
        ///
        /// Those that are often the same are kept together, so that elements can share
        /// them.
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct Computed {
            $($(#[$meta])* pub $group: Arc<$struct>,)*
            /// Whether it is absolutely positioned, and would be in a line otherwise. Its
            /// `display` no longer tells.
            pub was_inline: bool,
        }

        /// The groups that were last made, the newest first. Most elements look like one
        /// shortly before them, but it is not worth it to look through all.
        #[derive(Debug, Default)]
        pub(crate) struct Recent {
            $($group: VecDeque<Arc<$struct>>,)*
        }

        impl Computed {
            /// What an element has if no rule says anything of it.
            pub(crate) fn inherit(parent: &Self) -> Self {
                Self {
                    $($group: Arc::clone(
                        if $is_inherited { &parent.$group } else { &INITIAL.$group }
                    ),)*
                    was_inline: false,
                }
            }

            /// Reads a value. Nothing changes if it is not valid.
            pub(crate) fn set(
                &mut self,
                property: Property,
                values: &Values<'_>,
                reader: &Reader,
            ) -> Option<()> {
                match property {
                    $($(Property::$property => {
                        let read: Read<$type> = $read;
                        let value = whole(values, reader, read)?;
                        if self.$group.$field != value {
                            Arc::make_mut(&mut self.$group).$field = value;
                        }
                    })*)*
                }
                Some(())
            }

            /// Takes the value of another element.
            pub(crate) fn copy(&mut self, property: Property, from: &Self) {
                match property {
                    $($(Property::$property => {
                        if self.$group.$field != from.$group.$field {
                            Arc::make_mut(&mut self.$group).$field =
                                from.$group.$field.clone();
                        }
                    })*)*
                }
            }

            /// The style of a box that no element has, in one with this style.
            #[must_use]
            pub fn anonymous(&self) -> Self {
                let mut style = Self::inherit(self);
                style.border = Arc::clone(&NO_BORDER);
                style
            }

            /// Takes groups that are the same as those of an earlier element from there,
            /// and tells how much memory the others take.
            pub(crate) fn share(&mut self, recent: &mut Recent) -> usize {
                let mut fresh = 0_usize;
                $(if Arc::strong_count(&self.$group) == 1 {
                    let mut others = recent.$group.iter();
                    if let Some(same) = others.find(|other| **other == self.$group) {
                        self.$group = Arc::clone(same);
                    } else {
                        fresh = fresh.saturating_add(size_of::<$struct>());
                        recent.$group.truncate(RECENT.saturating_sub(1));
                        recent.$group.push_front(Arc::clone(&self.$group));
                    }
                })*
                fresh
            }

            /// What has to be done if this style becomes the other one.
            #[must_use]
            pub fn impact(&self, new: &Self) -> Impact {
                let mut impact = Impact::None;
                $(if !Arc::ptr_eq(&self.$group, &new.$group) {
                    $(if self.$group.$field != new.$group.$field {
                        impact = impact.max(Property::$property.impact());
                    })*
                })*
                if self.was_inline != new.was_inline {
                    impact = impact.max(Impact::Layout);
                }
                impact
            }

            /// The value of a property, as CSS writes it.
            #[must_use]
            pub fn show(&self, property: Property) -> String {
                match property {
                    $($(Property::$property => self.$group.$field.show(),)*)*
                }
            }
        }
    };
}

/// How many of each group [`Recent`] has.
const RECENT: usize = 8;

/// What has to be done after a change, the least first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Impact {
    /// Nothing.
    None,
    /// Draw again, with everything in the same place.
    Draw,
    /// Lay out again.
    Layout,
    /// Make other boxes, and lay them out.
    Boxes,
}

impl Property {
    /// What has to be done if its value changes.
    #[must_use]
    pub fn impact(self) -> Impact {
        match self {
            Self::Color
            | Self::BorderTopColor
            | Self::BorderRightColor
            | Self::BorderBottomColor
            | Self::BorderLeftColor
            | Self::BorderTopStyle
            | Self::BorderRightStyle
            | Self::BorderBottomStyle
            | Self::BorderLeftStyle
            | Self::BorderTopLeftRadius
            | Self::BorderTopRightRadius
            | Self::BorderBottomRightRadius
            | Self::BorderBottomLeftRadius
            | Self::BackgroundColor
            | Self::BackgroundImage
            | Self::BackgroundPositionX
            | Self::BackgroundPositionY
            | Self::BackgroundSize
            | Self::BackgroundRepeat
            | Self::BackgroundAttachment
            | Self::BackgroundOrigin
            | Self::BackgroundClip
            | Self::BoxShadow
            | Self::Opacity
            | Self::ZIndex
            | Self::EmptyCells => Impact::Draw,
            // The text in the boxes has its white space and case already changed.
            Self::Display
            | Self::Position
            | Self::Float
            | Self::WhiteSpaceCollapse
            | Self::TextTransform
            | Self::ListStyleType
            | Self::ListStylePosition
            | Self::UnicodeBidi => Impact::Boxes,
            _ => Impact::Layout,
        }
    }
}

/// A border without lines has no width, whatever the initial one is.
static NO_BORDER: LazyLock<Arc<BorderBoxStyle>> = LazyLock::new(|| {
    Arc::new(BorderBoxStyle {
        top_width: Pixels(0.0),
        right_width: Pixels(0.0),
        bottom_width: Pixels(0.0),
        left_width: Pixels(0.0),
        ..BorderBoxStyle::default()
    })
});

/// What every element has if nothing says otherwise.
pub(crate) static INITIAL: LazyLock<Computed> = LazyLock::new(Computed::default);

/// How a value is written, also where its type is not our own.
trait Show {
    fn show(&self) -> String;
}

impl<T: std::fmt::Display> Show for T {
    fn show(&self) -> String {
        self.to_string()
    }
}

properties! {
    /// Which way text goes. It decides what the logical properties mean.
    direction DirectionStyle true {
        Direction "direction" direction: TextDirection = TextDirection::Ltr, keyword;
    }
    /// The font.
    font FontStyle true {
        FontSize "font-size" size: Pixels = Pixels(16.0), |v, r| font_size(v, r).map(Pixels);
        FontWeight "font-weight" weight: Number = Number(400.0), |v, r| font_weight(v, r).map(Number);
        FontStyle "font-style" slant: Slant = Slant::Normal, slant;
        FontStretch "font-stretch" stretch: Percentage = Percentage(100.0), |v, r| stretch(v, r).map(Percentage);
        FontFamily "font-family" families: Families = Families([Family::Generic(Generic::Serif)].into()), |v, r| families(v, r).map(Families);
        FontKerning "font-kerning" kerning: FontKerning = FontKerning::Auto, keyword;
        FontVariantCaps "font-variant-caps" caps: FontVariantCaps = FontVariantCaps::Normal, keyword;
        LineHeight "line-height" line_height: LineHeight = LineHeight::Normal, line_height;
    }
    /// How text is set, and what else is passed on to what is in an element.
    text TextStyle true {
        Color "color" color: Color = Color::BLACK, color;
        TextAlign "text-align" align: TextAlign = TextAlign::Start, keyword;
        TextAlignLast "text-align-last" align_last: TextAlignLast = TextAlignLast::Auto, keyword;
        TextJustify "text-justify" justify: TextJustify = TextJustify::Auto, keyword;
        TextIndent "text-indent" indent: TextIndent = TextIndent { length: LengthPercentage::ZERO, hanging: false, each_line: false }, text_indent;
        LetterSpacing "letter-spacing" letter_spacing: LetterSpacing = LetterSpacing(LengthPercentage::ZERO), letter_spacing;
        WordSpacing "word-spacing" word_spacing: LengthPercentage = LengthPercentage::ZERO, word_spacing;
        TextTransform "text-transform" transform: TextTransform = TextTransform::default(), text_transform;
        WhiteSpaceCollapse "white-space-collapse" white_space: WhiteSpaceCollapse = WhiteSpaceCollapse::Collapse, keyword;
        TextWrapMode "text-wrap-mode" wrap: TextWrapMode = TextWrapMode::Wrap, keyword;
        TextWrapStyle "text-wrap-style" wrap_style: TextWrapStyle = TextWrapStyle::Auto, keyword;
        TabSize "tab-size" tab_size: TabSize = TabSize::Spaces(8.0), tab_size;
        WordBreak "word-break" word_break: WordBreak = WordBreak::Normal, keyword;
        OverflowWrap "overflow-wrap" overflow_wrap: OverflowWrap = OverflowWrap::Normal, keyword;
        LineBreak "line-break" line_break: LineBreak = LineBreak::Auto, keyword;
        Hyphens "hyphens" hyphens: Hyphens = Hyphens::Manual, keyword;
        ListStyleType "list-style-type" list_type: ListStyleType = ListStyleType::Counter("disc".into()), list_style_type;
        ListStylePosition "list-style-position" list_position: ListStylePosition = ListStylePosition::Outside, keyword;
        Visibility "visibility" visibility: Visibility = Visibility::Visible, keyword;
        BorderCollapse "border-collapse" border_collapse: BorderCollapse = BorderCollapse::Separate, keyword;
        BorderSpacing "border-spacing" border_spacing: Spacing = Spacing(0.0, 0.0), |v, r| border_spacing(v, r).map(|(across, down)| Spacing(across, down));
        CaptionSide "caption-side" caption_side: CaptionSide = CaptionSide::Top, keyword;
        EmptyCells "empty-cells" empty_cells: EmptyCells = EmptyCells::Show, keyword;
    }
    /// The box, its size and its place.
    boxes BoxStyle false {
        Display "display" display: Display = Display::INLINE, display;
        Position "position" position: Position = Position::Static, keyword;
        Float "float" float: Float = Float::None, keyword;
        Clear "clear" clear: Clear = Clear::None, keyword;
        BoxSizing "box-sizing" sizing: BoxSizing = BoxSizing::Content, keyword;
        Width "width" width: Size = Size::Auto, size;
        Height "height" height: Size = Size::Auto, size;
        MinWidth "min-width" min_width: Size = Size::Auto, min_size;
        MinHeight "min-height" min_height: Size = Size::Auto, min_size;
        MaxWidth "max-width" max_width: Size = Size::None, max_size;
        MaxHeight "max-height" max_height: Size = Size::None, max_size;
        AspectRatio "aspect-ratio" aspect_ratio: AspectRatio = AspectRatio::AUTO, aspect_ratio;
        MarginTop "margin-top" margin_top: AutoLength = AutoLength::ZERO, auto_length;
        MarginRight "margin-right" margin_right: AutoLength = AutoLength::ZERO, auto_length;
        MarginBottom "margin-bottom" margin_bottom: AutoLength = AutoLength::ZERO, auto_length;
        MarginLeft "margin-left" margin_left: AutoLength = AutoLength::ZERO, auto_length;
        PaddingTop "padding-top" padding_top: LengthPercentage = LengthPercentage::ZERO, padding;
        PaddingRight "padding-right" padding_right: LengthPercentage = LengthPercentage::ZERO, padding;
        PaddingBottom "padding-bottom" padding_bottom: LengthPercentage = LengthPercentage::ZERO, padding;
        PaddingLeft "padding-left" padding_left: LengthPercentage = LengthPercentage::ZERO, padding;
        Top "top" top: AutoLength = AutoLength::Auto, auto_length;
        Right "right" right: AutoLength = AutoLength::Auto, auto_length;
        Bottom "bottom" bottom: AutoLength = AutoLength::Auto, auto_length;
        Left "left" left: AutoLength = AutoLength::Auto, auto_length;
        ZIndex "z-index" z_index: ZIndex = ZIndex::Auto, z_index;
        OverflowX "overflow-x" overflow_x: Overflow = Overflow::Visible, keyword;
        OverflowY "overflow-y" overflow_y: Overflow = Overflow::Visible, keyword;
        AlignmentBaseline "alignment-baseline" alignment_baseline: AlignmentBaseline = AlignmentBaseline::Baseline, keyword;
        BaselineShift "baseline-shift" baseline_shift: BaselineShift = BaselineShift::Length(LengthPercentage::ZERO), baseline_shift;
        BaselineSource "baseline-source" baseline_source: BaselineSource = BaselineSource::Auto, keyword;
        UnicodeBidi "unicode-bidi" unicode_bidi: UnicodeBidi = UnicodeBidi::Normal, keyword;
        TableLayout "table-layout" table_layout: TableLayout = TableLayout::Auto, keyword;
    }
    /// The borders.
    border BorderBoxStyle false {
        BorderTopWidth "border-top-width" top_width: Pixels = Pixels(3.0), |v, r| border_width(v, r).map(Pixels);
        BorderRightWidth "border-right-width" right_width: Pixels = Pixels(3.0), |v, r| border_width(v, r).map(Pixels);
        BorderBottomWidth "border-bottom-width" bottom_width: Pixels = Pixels(3.0), |v, r| border_width(v, r).map(Pixels);
        BorderLeftWidth "border-left-width" left_width: Pixels = Pixels(3.0), |v, r| border_width(v, r).map(Pixels);
        BorderTopStyle "border-top-style" top_style: BorderStyle = BorderStyle::None, keyword;
        BorderRightStyle "border-right-style" right_style: BorderStyle = BorderStyle::None, keyword;
        BorderBottomStyle "border-bottom-style" bottom_style: BorderStyle = BorderStyle::None, keyword;
        BorderLeftStyle "border-left-style" left_style: BorderStyle = BorderStyle::None, keyword;
        BorderTopColor "border-top-color" top_color: Color = Color::Current, color;
        BorderRightColor "border-right-color" right_color: Color = Color::Current, color;
        BorderBottomColor "border-bottom-color" bottom_color: Color = Color::Current, color;
        BorderLeftColor "border-left-color" left_color: Color = Color::Current, color;
        BorderTopLeftRadius "border-top-left-radius" top_left: Radius = Radius::ZERO, radius;
        BorderTopRightRadius "border-top-right-radius" top_right: Radius = Radius::ZERO, radius;
        BorderBottomRightRadius "border-bottom-right-radius" bottom_right: Radius = Radius::ZERO, radius;
        BorderBottomLeftRadius "border-bottom-left-radius" bottom_left: Radius = Radius::ZERO, radius;
    }
    /// How boxes share room: flexboxes, and what grids have in common with them.
    flex FlexStyle false {
        FlexDirection "flex-direction" direction: FlexDirection = FlexDirection::Row, keyword;
        FlexWrap "flex-wrap" wrap: FlexWrap = FlexWrap::None, keyword;
        FlexGrow "flex-grow" grow: Number = Number(0.0), |v, r| number(v, r).map(Number);
        FlexShrink "flex-shrink" shrink: Number = Number(1.0), |v, r| number(v, r).map(Number);
        FlexBasis "flex-basis" basis: Size = Size::Auto, flex_basis;
        Order "order" order: i32 = 0, integer;
        AlignContent "align-content" align_content: Alignment = Alignment::NORMAL, align_content;
        AlignItems "align-items" align_items: Alignment = Alignment::NORMAL, align_items;
        AlignSelf "align-self" align_self: Alignment = Alignment::AUTO, align_self;
        JustifyContent "justify-content" justify_content: Alignment = Alignment::NORMAL, justify_content;
        JustifyItems "justify-items" justify_items: Alignment = Alignment::NORMAL, justify_items;
        JustifySelf "justify-self" justify_self: Alignment = Alignment::AUTO, justify_self;
        RowGap "row-gap" row_gap: Gap = Gap::Normal, gap;
        ColumnGap "column-gap" column_gap: Gap = Gap::Normal, gap;
    }
    /// The rows and columns of a grid.
    grid GridStyle false {
        GridTemplateColumns "grid-template-columns" columns: TrackList = TrackList::none(), track_list;
        GridTemplateRows "grid-template-rows" rows: TrackList = TrackList::none(), track_list;
        GridTemplateAreas "grid-template-areas" areas: Areas = Areas::none(), areas;
        GridAutoColumns "grid-auto-columns" auto_columns: AutoTracks = AutoTracks::auto(), auto_tracks;
        GridAutoRows "grid-auto-rows" auto_rows: AutoTracks = AutoTracks::auto(), auto_tracks;
        GridAutoFlow "grid-auto-flow" auto_flow: AutoFlow = AutoFlow::ROW, auto_flow;
    }
    /// Where a box is in a grid.
    area AreaStyle false {
        GridRowStart "grid-row-start" row_start: GridLine = GridLine::Auto, grid_line;
        GridRowEnd "grid-row-end" row_end: GridLine = GridLine::Auto, grid_line;
        GridColumnStart "grid-column-start" column_start: GridLine = GridLine::Auto, grid_line;
        GridColumnEnd "grid-column-end" column_end: GridLine = GridLine::Auto, grid_line;
    }
    /// What is drawn, so far as it is known here.
    paint PaintStyle false {
        BackgroundColor "background-color" background_color: Color = Color::TRANSPARENT, color;
        BackgroundImage "background-image" images: List<Image> = List([Image::None].into()), |v, r| list(v, r, image);
        BackgroundPositionX "background-position-x" x: List<Edge> = List([Edge::START].into()), |v, r| list(v, r, edge_across);
        BackgroundPositionY "background-position-y" y: List<Edge> = List([Edge::START].into()), |v, r| list(v, r, edge_down);
        BackgroundSize "background-size" sizes: List<BackgroundSize> = List([BackgroundSize::Of(AutoLength::Auto, AutoLength::Auto)].into()), |v, r| list(v, r, background_size);
        BackgroundRepeat "background-repeat" repeats: List<BackgroundRepeat> = List([BackgroundRepeat(Tile::Repeat, Tile::Repeat)].into()), |v, r| list(v, r, background_repeat);
        BackgroundAttachment "background-attachment" attachments: List<Attachment> = List([Attachment::Scroll].into()), |v, r| list(v, r, keyword);
        BackgroundOrigin "background-origin" origins: List<BackgroundBox> = List([BackgroundBox::Padding].into()), |v, r| list(v, r, keyword);
        BackgroundClip "background-clip" clips: List<BackgroundBox> = List([BackgroundBox::Border].into()), |v, r| list(v, r, keyword);
        BoxShadow "box-shadow" shadows: Shadows = Shadows([].into()), shadows;
        Opacity "opacity" opacity: Number = Number(1.0), |v, r| alpha(v, r).map(Number);
    }
}

static BY_NAME: LazyLock<HashMap<&'static str, Property>> = LazyLock::new(|| {
    let all = Property::ALL.iter();
    all.map(|property| (property.name(), *property)).collect()
});

impl Property {
    /// The property of this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        BY_NAME.get(&*name.to_ascii_lowercase()).copied()
    }

    /// What a name in a declaration stands for where text goes from left to right: one
    /// property, or those of a shorthand. There are none if it is not known.
    #[must_use]
    pub fn all_of(name: &str) -> Vec<Self> {
        match Longhand::from_name(name) {
            Some(longhand) => vec![longhand.ltr],
            None => Shorthand::from_name(name)
                .map(|shorthand| shorthand.longhands().map(|longhand| longhand.ltr).collect())
                .unwrap_or_default(),
        }
    }

    /// Whether `all` is not about it: these two are of the document and not of its
    /// style.
    pub(crate) fn is_beyond_all(self) -> bool {
        matches!(self, Self::Direction | Self::UnicodeBidi)
    }

    /// Whether it is of the font, so that others may depend on it.
    pub(crate) fn is_of_font(self) -> bool {
        self <= Self::LineHeight
    }
}

/// A property that a declaration can be for: one, or a logical one, which is another
/// where text goes from right to left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Longhand {
    pub(crate) ltr: Property,
    pub(crate) rtl: Property,
}

impl Longhand {
    pub(crate) const fn same(property: Property) -> Self {
        Self {
            ltr: property,
            rtl: property,
        }
    }

    pub(crate) const fn flipped(self) -> Self {
        Self {
            ltr: self.rtl,
            rtl: self.ltr,
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        if let Some(property) = Property::from_name(name) {
            return Some(Self::same(property));
        }
        let name = name.to_ascii_lowercase();
        LOGICAL
            .iter()
            .find(|(other, _)| *other == name)
            .map(|(_, longhand)| *longhand)
    }

    /// Which it is, given the direction of the text.
    pub(crate) fn property(self, direction: TextDirection) -> Property {
        match direction {
            TextDirection::Ltr => self.ltr,
            TextDirection::Rtl => self.rtl,
        }
    }
}

pub(crate) const fn inline(start: Property, end: Property) -> Longhand {
    Longhand {
        ltr: start,
        rtl: end,
    }
}

/// The logical properties, and the older names of some others. Lines always go down
/// the page: vertical text comes later.
const LOGICAL: &[(&str, Longhand)] = {
    use Property as P;
    const fn same(property: Property) -> Longhand {
        Longhand::same(property)
    }
    &[
        (
            "border-start-start-radius",
            inline(P::BorderTopLeftRadius, P::BorderTopRightRadius),
        ),
        (
            "border-start-end-radius",
            inline(P::BorderTopRightRadius, P::BorderTopLeftRadius),
        ),
        (
            "border-end-start-radius",
            inline(P::BorderBottomLeftRadius, P::BorderBottomRightRadius),
        ),
        (
            "border-end-end-radius",
            inline(P::BorderBottomRightRadius, P::BorderBottomLeftRadius),
        ),
        ("inline-size", same(P::Width)),
        ("block-size", same(P::Height)),
        ("min-inline-size", same(P::MinWidth)),
        ("min-block-size", same(P::MinHeight)),
        ("max-inline-size", same(P::MaxWidth)),
        ("max-block-size", same(P::MaxHeight)),
        ("margin-block-start", same(P::MarginTop)),
        ("margin-block-end", same(P::MarginBottom)),
        ("margin-inline-start", inline(P::MarginLeft, P::MarginRight)),
        ("margin-inline-end", inline(P::MarginRight, P::MarginLeft)),
        ("padding-block-start", same(P::PaddingTop)),
        ("padding-block-end", same(P::PaddingBottom)),
        (
            "padding-inline-start",
            inline(P::PaddingLeft, P::PaddingRight),
        ),
        (
            "padding-inline-end",
            inline(P::PaddingRight, P::PaddingLeft),
        ),
        ("inset-block-start", same(P::Top)),
        ("inset-block-end", same(P::Bottom)),
        ("inset-inline-start", inline(P::Left, P::Right)),
        ("inset-inline-end", inline(P::Right, P::Left)),
        ("overflow-block", same(P::OverflowY)),
        ("overflow-inline", same(P::OverflowX)),
        ("border-block-start-width", same(P::BorderTopWidth)),
        ("border-block-end-width", same(P::BorderBottomWidth)),
        (
            "border-inline-start-width",
            inline(P::BorderLeftWidth, P::BorderRightWidth),
        ),
        (
            "border-inline-end-width",
            inline(P::BorderRightWidth, P::BorderLeftWidth),
        ),
        ("border-block-start-style", same(P::BorderTopStyle)),
        ("border-block-end-style", same(P::BorderBottomStyle)),
        (
            "border-inline-start-style",
            inline(P::BorderLeftStyle, P::BorderRightStyle),
        ),
        (
            "border-inline-end-style",
            inline(P::BorderRightStyle, P::BorderLeftStyle),
        ),
        ("border-block-start-color", same(P::BorderTopColor)),
        ("border-block-end-color", same(P::BorderBottomColor)),
        (
            "border-inline-start-color",
            inline(P::BorderLeftColor, P::BorderRightColor),
        ),
        (
            "border-inline-end-color",
            inline(P::BorderRightColor, P::BorderLeftColor),
        ),
        ("word-wrap", same(P::OverflowWrap)),
        ("grid-row-gap", same(P::RowGap)),
        ("grid-column-gap", same(P::ColumnGap)),
    ]
};

impl TextStyle {
    /// How the last line is aligned, and each one before a break:
    /// [CSS Text 4](https://drafts.csswg.org/css-text-4/#text-align-last-property).
    #[must_use]
    pub fn last_line(&self) -> TextAlign {
        match (self.align_last, self.align) {
            (TextAlignLast::Auto, TextAlign::Justify) | (TextAlignLast::Start, _) => {
                TextAlign::Start
            }
            (TextAlignLast::Auto | TextAlignLast::MatchParent, align) => align,
            (TextAlignLast::End, _) => TextAlign::End,
            (TextAlignLast::Left, _) => TextAlign::Left,
            (TextAlignLast::Right, _) => TextAlign::Right,
            (TextAlignLast::Center, _) => TextAlign::Center,
            (TextAlignLast::Justify, _) => TextAlign::Justify,
        }
    }
}
