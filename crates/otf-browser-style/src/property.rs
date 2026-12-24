/// A property of CSS that is known here, and is not a shorthand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Property(usize);

impl Property {
    /// The property of this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        PROPERTIES
            .binary_search_by(|(other, _)| (*other).cmp(&name))
            .ok()
            .map(Self)
    }

    /// Its name, in lower case.
    #[must_use]
    pub fn name(self) -> &'static str {
        PROPERTIES.get(self.0).map_or("", |(name, _)| name)
    }

    /// Whether an element without a value of its own has that of its parent, and not
    /// the initial one.
    #[must_use]
    pub fn is_inherited(self) -> bool {
        PROPERTIES
            .get(self.0)
            .is_some_and(|(_, is_inherited)| *is_inherited)
    }

    /// Whether `all` is not about it: these two are of the document and not of its
    /// style.
    pub(crate) fn is_beyond_all(self) -> bool {
        matches!(self.name(), "direction" | "unicode-bidi")
    }

    /// All of them.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..PROPERTIES.len()).map(Self)
    }
}

/// By name, with whether they are inherited.
const PROPERTIES: &[(&str, bool)] = &[
    ("accent-color", true),
    ("align-content", false),
    ("align-items", false),
    ("align-self", false),
    ("aspect-ratio", false),
    ("backdrop-filter", false),
    ("background-attachment", false),
    ("background-blend-mode", false),
    ("background-clip", false),
    ("background-color", false),
    ("background-image", false),
    ("background-origin", false),
    ("background-position-x", false),
    ("background-position-y", false),
    ("background-repeat", false),
    ("background-size", false),
    ("block-size", false),
    ("border-block-end-color", false),
    ("border-block-end-style", false),
    ("border-block-end-width", false),
    ("border-block-start-color", false),
    ("border-block-start-style", false),
    ("border-block-start-width", false),
    ("border-bottom-color", false),
    ("border-bottom-left-radius", false),
    ("border-bottom-right-radius", false),
    ("border-bottom-style", false),
    ("border-bottom-width", false),
    ("border-collapse", true),
    ("border-end-end-radius", false),
    ("border-end-start-radius", false),
    ("border-image-outset", false),
    ("border-image-repeat", false),
    ("border-image-slice", false),
    ("border-image-source", false),
    ("border-image-width", false),
    ("border-inline-end-color", false),
    ("border-inline-end-style", false),
    ("border-inline-end-width", false),
    ("border-inline-start-color", false),
    ("border-inline-start-style", false),
    ("border-inline-start-width", false),
    ("border-left-color", false),
    ("border-left-style", false),
    ("border-left-width", false),
    ("border-right-color", false),
    ("border-right-style", false),
    ("border-right-width", false),
    ("border-spacing", true),
    ("border-start-end-radius", false),
    ("border-start-start-radius", false),
    ("border-top-color", false),
    ("border-top-left-radius", false),
    ("border-top-right-radius", false),
    ("border-top-style", false),
    ("border-top-width", false),
    ("bottom", false),
    ("box-decoration-break", false),
    ("box-shadow", false),
    ("box-sizing", false),
    ("caption-side", true),
    ("caret-color", true),
    ("clear", false),
    ("clip-path", false),
    ("clip-rule", true),
    ("color", true),
    ("color-scheme", true),
    ("column-gap", false),
    ("contain", false),
    ("content", false),
    ("content-visibility", false),
    ("counter-increment", false),
    ("counter-reset", false),
    ("counter-set", false),
    ("cursor", true),
    ("direction", true),
    ("display", false),
    ("empty-cells", true),
    ("fill", true),
    ("fill-opacity", true),
    ("fill-rule", true),
    ("filter", false),
    ("flex-basis", false),
    ("flex-direction", false),
    ("flex-grow", false),
    ("flex-shrink", false),
    ("flex-wrap", false),
    ("float", false),
    ("font-family", true),
    ("font-feature-settings", true),
    ("font-kerning", true),
    ("font-size", true),
    ("font-size-adjust", true),
    ("font-stretch", true),
    ("font-style", true),
    ("font-variant-caps", true),
    ("font-variant-east-asian", true),
    ("font-variant-ligatures", true),
    ("font-variant-numeric", true),
    ("font-variation-settings", true),
    ("font-weight", true),
    ("grid-auto-columns", false),
    ("grid-auto-flow", false),
    ("grid-auto-rows", false),
    ("grid-column-end", false),
    ("grid-column-start", false),
    ("grid-row-end", false),
    ("grid-row-start", false),
    ("grid-template-areas", false),
    ("grid-template-columns", false),
    ("grid-template-rows", false),
    ("height", false),
    ("hyphenate-character", true),
    ("hyphens", true),
    ("image-rendering", true),
    ("inline-size", false),
    ("inset-block-end", false),
    ("inset-block-start", false),
    ("inset-inline-end", false),
    ("inset-inline-start", false),
    ("isolation", false),
    ("justify-content", false),
    ("justify-items", false),
    ("justify-self", false),
    ("left", false),
    ("letter-spacing", true),
    ("line-break", true),
    ("line-height", true),
    ("list-style-image", true),
    ("list-style-position", true),
    ("list-style-type", true),
    ("margin-block-end", false),
    ("margin-block-start", false),
    ("margin-bottom", false),
    ("margin-inline-end", false),
    ("margin-inline-start", false),
    ("margin-left", false),
    ("margin-right", false),
    ("margin-top", false),
    ("max-block-size", false),
    ("max-height", false),
    ("max-inline-size", false),
    ("max-width", false),
    ("min-block-size", false),
    ("min-height", false),
    ("min-inline-size", false),
    ("min-width", false),
    ("mix-blend-mode", false),
    ("object-fit", false),
    ("object-position", false),
    ("opacity", false),
    ("order", false),
    ("orphans", true),
    ("outline-color", false),
    ("outline-offset", false),
    ("outline-style", false),
    ("outline-width", false),
    ("overflow-anchor", false),
    ("overflow-block", false),
    ("overflow-inline", false),
    ("overflow-wrap", true),
    ("overflow-x", false),
    ("overflow-y", false),
    ("overscroll-behavior-x", false),
    ("overscroll-behavior-y", false),
    ("padding-block-end", false),
    ("padding-block-start", false),
    ("padding-bottom", false),
    ("padding-inline-end", false),
    ("padding-inline-start", false),
    ("padding-left", false),
    ("padding-right", false),
    ("padding-top", false),
    ("paint-order", true),
    ("perspective", false),
    ("perspective-origin", false),
    ("pointer-events", true),
    ("position", false),
    ("quotes", true),
    ("resize", false),
    ("right", false),
    ("rotate", false),
    ("row-gap", false),
    ("scale", false),
    ("scroll-behavior", false),
    ("scrollbar-color", false),
    ("scrollbar-gutter", false),
    ("scrollbar-width", false),
    ("stroke", true),
    ("stroke-dasharray", true),
    ("stroke-dashoffset", true),
    ("stroke-linecap", true),
    ("stroke-linejoin", true),
    ("stroke-miterlimit", true),
    ("stroke-opacity", true),
    ("stroke-width", true),
    ("tab-size", true),
    ("table-layout", false),
    ("text-align", true),
    ("text-align-last", true),
    ("text-anchor", true),
    ("text-decoration-color", false),
    ("text-decoration-line", false),
    ("text-decoration-skip-ink", true),
    ("text-decoration-style", false),
    ("text-decoration-thickness", false),
    ("text-indent", true),
    ("text-justify", true),
    ("text-overflow", false),
    ("text-shadow", true),
    ("text-transform", true),
    ("text-underline-offset", true),
    ("text-underline-position", true),
    ("text-wrap-mode", true),
    ("text-wrap-style", true),
    ("top", false),
    ("transform", false),
    ("transform-origin", false),
    ("transform-style", false),
    ("translate", false),
    ("unicode-bidi", false),
    ("user-select", false),
    ("vertical-align", false),
    ("visibility", true),
    ("white-space-collapse", true),
    ("widows", true),
    ("width", false),
    ("will-change", false),
    ("word-break", true),
    ("word-spacing", true),
    ("z-index", false),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn are_found_by_name() {
        assert!(PROPERTIES.is_sorted());
        for property in Property::all() {
            assert_eq!(Property::from_name(property.name()), Some(property));
        }
        assert!(Property::from_name("Color").is_some_and(Property::is_inherited));
        assert_eq!(Property::from_name("-webkit-user-select"), None);
    }
}
