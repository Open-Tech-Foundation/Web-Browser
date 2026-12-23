//! What SVG and MathML need: names with capitals, which HTML's tags lose, and
//! attributes with namespaces.

use crate::token::{Attribute, AttributeNamespace, Tag};

/// Gives an SVG element its capitals back.
pub(crate) fn adjust_svg_name(tag: &mut Tag) {
    restore(&mut tag.name, SVG_NAMES);
}

/// Gives SVG attributes their capitals back.
pub(crate) fn adjust_svg_attributes(tag: &mut Tag) {
    for attribute in &mut tag.attributes {
        restore(&mut attribute.name, SVG_ATTRIBUTES);
    }
}

/// Gives a MathML attribute its capitals back.
pub(crate) fn adjust_mathml_attributes(tag: &mut Tag) {
    for attribute in &mut tag.attributes {
        restore(&mut attribute.name, &["definitionURL"]);
    }
}

/// Turns the prefixes that HTML knows into namespaces.
pub(crate) fn adjust_foreign_attributes(tag: &mut Tag) {
    for attribute in &mut tag.attributes {
        let Attribute {
            namespace, name, ..
        } = attribute;
        let (new, local) = match name.as_str() {
            "xlink:actuate" | "xlink:arcrole" | "xlink:href" | "xlink:role" | "xlink:show"
            | "xlink:title" | "xlink:type" => (AttributeNamespace::XLink, "xlink:"),
            "xml:lang" | "xml:space" => (AttributeNamespace::Xml, "xml:"),
            "xmlns:xlink" => (AttributeNamespace::Xmlns, "xmlns:"),
            "xmlns" => (AttributeNamespace::Xmlns, ""),
            _ => continue,
        };
        *namespace = new;
        name.drain(..local.len());
    }
}

/// Replaces a name in lower case by the same one in `names`, sorted without
/// regard to case.
fn restore(name: &mut String, names: &[&str]) {
    let found = names.binary_search_by(|known| {
        known
            .bytes()
            .map(|b| b.to_ascii_lowercase())
            .cmp(name.bytes())
    });
    if let Some(known) = found.ok().and_then(|index| names.get(index)) {
        (*known).clone_into(name);
    }
}

const SVG_NAMES: &[&str] = &[
    "altGlyph",
    "altGlyphDef",
    "altGlyphItem",
    "animateColor",
    "animateMotion",
    "animateTransform",
    "clipPath",
    "feBlend",
    "feColorMatrix",
    "feComponentTransfer",
    "feComposite",
    "feConvolveMatrix",
    "feDiffuseLighting",
    "feDisplacementMap",
    "feDistantLight",
    "feDropShadow",
    "feFlood",
    "feFuncA",
    "feFuncB",
    "feFuncG",
    "feFuncR",
    "feGaussianBlur",
    "feImage",
    "feMerge",
    "feMergeNode",
    "feMorphology",
    "feOffset",
    "fePointLight",
    "feSpecularLighting",
    "feSpotLight",
    "feTile",
    "feTurbulence",
    "foreignObject",
    "glyphRef",
    "linearGradient",
    "radialGradient",
    "textPath",
];

const SVG_ATTRIBUTES: &[&str] = &[
    "attributeName",
    "attributeType",
    "baseFrequency",
    "baseProfile",
    "calcMode",
    "clipPathUnits",
    "diffuseConstant",
    "edgeMode",
    "filterUnits",
    "glyphRef",
    "gradientTransform",
    "gradientUnits",
    "kernelMatrix",
    "kernelUnitLength",
    "keyPoints",
    "keySplines",
    "keyTimes",
    "lengthAdjust",
    "limitingConeAngle",
    "markerHeight",
    "markerUnits",
    "markerWidth",
    "maskContentUnits",
    "maskUnits",
    "numOctaves",
    "pathLength",
    "patternContentUnits",
    "patternTransform",
    "patternUnits",
    "pointsAtX",
    "pointsAtY",
    "pointsAtZ",
    "preserveAlpha",
    "preserveAspectRatio",
    "primitiveUnits",
    "refX",
    "refY",
    "repeatCount",
    "repeatDur",
    "requiredExtensions",
    "requiredFeatures",
    "specularConstant",
    "specularExponent",
    "spreadMethod",
    "startOffset",
    "stdDeviation",
    "stitchTiles",
    "surfaceScale",
    "systemLanguage",
    "tableValues",
    "targetX",
    "targetY",
    "textLength",
    "viewBox",
    "viewTarget",
    "xChannelSelector",
    "yChannelSelector",
    "zoomAndPan",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sorted() {
        for names in [SVG_NAMES, SVG_ATTRIBUTES] {
            assert!(names.is_sorted_by_key(|name| name.to_ascii_lowercase()));
        }
    }
}
