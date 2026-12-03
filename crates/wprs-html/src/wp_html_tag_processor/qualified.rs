//! Foreign-content name adjustments from WP_HTML_Tag_Processor
//! (get_qualified_tag_name and get_qualified_attribute_name).

const SVG_TAGS: &[(&str, &str)] = &[
    ("altglyph", "altGlyph"),
    ("altglyphdef", "altGlyphDef"),
    ("altglyphitem", "altGlyphItem"),
    ("animatecolor", "animateColor"),
    ("animatemotion", "animateMotion"),
    ("animatetransform", "animateTransform"),
    ("clippath", "clipPath"),
    ("feblend", "feBlend"),
    ("fecolormatrix", "feColorMatrix"),
    ("fecomponenttransfer", "feComponentTransfer"),
    ("fecomposite", "feComposite"),
    ("feconvolvematrix", "feConvolveMatrix"),
    ("fediffuselighting", "feDiffuseLighting"),
    ("fedisplacementmap", "feDisplacementMap"),
    ("fedistantlight", "feDistantLight"),
    ("fedropshadow", "feDropShadow"),
    ("feflood", "feFlood"),
    ("fefunca", "feFuncA"),
    ("fefuncb", "feFuncB"),
    ("fefuncg", "feFuncG"),
    ("fefuncr", "feFuncR"),
    ("fegaussianblur", "feGaussianBlur"),
    ("feimage", "feImage"),
    ("femerge", "feMerge"),
    ("femergenode", "feMergeNode"),
    ("femorphology", "feMorphology"),
    ("feoffset", "feOffset"),
    ("fepointlight", "fePointLight"),
    ("fespecularlighting", "feSpecularLighting"),
    ("fespotlight", "feSpotLight"),
    ("fetile", "feTile"),
    ("feturbulence", "feTurbulence"),
    ("foreignobject", "foreignObject"),
    ("glyphref", "glyphRef"),
    ("lineargradient", "linearGradient"),
    ("radialgradient", "radialGradient"),
    ("textpath", "textPath"),
];
const SVG_ATTRS: &[(&str, &str)] = &[
    ("attributename", "attributeName"),
    ("attributetype", "attributeType"),
    ("basefrequency", "baseFrequency"),
    ("baseprofile", "baseProfile"),
    ("calcmode", "calcMode"),
    ("clippathunits", "clipPathUnits"),
    ("diffuseconstant", "diffuseConstant"),
    ("edgemode", "edgeMode"),
    ("filterunits", "filterUnits"),
    ("glyphref", "glyphRef"),
    ("gradienttransform", "gradientTransform"),
    ("gradientunits", "gradientUnits"),
    ("kernelmatrix", "kernelMatrix"),
    ("kernelunitlength", "kernelUnitLength"),
    ("keypoints", "keyPoints"),
    ("keysplines", "keySplines"),
    ("keytimes", "keyTimes"),
    ("lengthadjust", "lengthAdjust"),
    ("limitingconeangle", "limitingConeAngle"),
    ("markerheight", "markerHeight"),
    ("markerunits", "markerUnits"),
    ("markerwidth", "markerWidth"),
    ("maskcontentunits", "maskContentUnits"),
    ("maskunits", "maskUnits"),
    ("numoctaves", "numOctaves"),
    ("pathlength", "pathLength"),
    ("patterncontentunits", "patternContentUnits"),
    ("patterntransform", "patternTransform"),
    ("patternunits", "patternUnits"),
    ("pointsatx", "pointsAtX"),
    ("pointsaty", "pointsAtY"),
    ("pointsatz", "pointsAtZ"),
    ("preservealpha", "preserveAlpha"),
    ("preserveaspectratio", "preserveAspectRatio"),
    ("primitiveunits", "primitiveUnits"),
    ("refx", "refX"),
    ("refy", "refY"),
    ("repeatcount", "repeatCount"),
    ("repeatdur", "repeatDur"),
    ("requiredextensions", "requiredExtensions"),
    ("requiredfeatures", "requiredFeatures"),
    ("specularconstant", "specularConstant"),
    ("specularexponent", "specularExponent"),
    ("spreadmethod", "spreadMethod"),
    ("startoffset", "startOffset"),
    ("stddeviation", "stdDeviation"),
    ("stitchtiles", "stitchTiles"),
    ("surfacescale", "surfaceScale"),
    ("systemlanguage", "systemLanguage"),
    ("tablevalues", "tableValues"),
    ("targetx", "targetX"),
    ("targety", "targetY"),
    ("textlength", "textLength"),
    ("viewbox", "viewBox"),
    ("viewtarget", "viewTarget"),
    ("xchannelselector", "xChannelSelector"),
    ("ychannelselector", "yChannelSelector"),
    ("zoomandpan", "zoomAndPan"),
];
const FOREIGN_ATTRS: &[(&str, &str)] = &[
    ("xmlns", "xmlns"),
    ("xlink:actuate", "xlink actuate"),
    ("xlink:arcrole", "xlink arcrole"),
    ("xlink:href", "xlink href"),
    ("xlink:role", "xlink role"),
    ("xlink:show", "xlink show"),
    ("xlink:title", "xlink title"),
    ("xlink:type", "xlink type"),
    ("xml:lang", "xml lang"),
    ("xml:space", "xml space"),
    ("xmlns:xlink", "xmlns xlink"),
];

fn lookup(table: &[(&str, &'static str)], lower: &[u8]) -> Option<&'static str> {
    table
        .iter()
        .find(|(k, _)| k.as_bytes() == lower)
        .map(|(_, v)| *v)
}

/// get_qualified_tag_name for a tag name (as get_tag returns it) in `namespace`.
pub fn qualified_tag_name(namespace: &str, tag_name: &[u8]) -> Vec<u8> {
    if namespace == "html" {
        return tag_name.to_vec();
    }
    let lower = tag_name.to_ascii_lowercase();
    match namespace {
        "math" => lower,
        "svg" => match lookup(SVG_TAGS, &lower) {
            Some(name) => name.as_bytes().to_vec(),
            None => lower,
        },
        _ => tag_name.to_vec(),
    }
}

/// get_qualified_attribute_name for a matched tag in `namespace`.
pub fn qualified_attribute_name(namespace: &str, attribute_name: &[u8]) -> Vec<u8> {
    let lower = attribute_name.to_ascii_lowercase();
    if namespace == "math" && lower == b"definitionurl" {
        return b"definitionURL".to_vec();
    }
    if namespace == "svg"
        && let Some(name) = lookup(SVG_ATTRS, &lower)
    {
        return name.as_bytes().to_vec();
    }
    if namespace != "html"
        && let Some(name) = lookup(FOREIGN_ATTRS, &lower)
    {
        return name.as_bytes().to_vec();
    }
    attribute_name.to_vec()
}
