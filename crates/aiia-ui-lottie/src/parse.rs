//! Reading a Lottie file, and finding what the renderer lacks.
//!
//! The reader accepts a whitelist. A key it does not know is a finding, and so is every feature
//! the canvas player does not draw: animated properties, masks, mattes, effects, strokes,
//! gradients, shapes other than bezier paths, modifiers, text, images, time remapping and the
//! rest. Static values are read the way lottie-web reads them, including the rounding to `f32`
//! that its typed arrays do.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::canvas::FillRule;
use crate::matrix::{Matrix, property_matrix};
use crate::model::{Animation, Comp, Content, Layer};
use crate::num::f32r;
use crate::report::{Finding, Report};
use crate::styles::{FillData, GroupTransform, Item, PathData, Vertex, build_styles};

/// `Math.PI / 180`, the constant lottie-web uses for degrees.
const DEG_TO_RADS: f64 = std::f64::consts::PI / 180.0;

/// The colours an animation is drawn with.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Palette {
    /// The colours of the file.
    #[default]
    Light,
    /// Every fill colour inverted, as the page does on a dark theme (`1 - c` for red, green, blue).
    Dark,
}

/// Why a file could not be turned into an [`Animation`].
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{} unsupported feature(s), first: {}", .0.findings.len(), first_finding(.0))]
    Unsupported(Box<Report>),
}

fn first_finding(report: &Report) -> String {
    report
        .findings
        .first()
        .map(ToString::to_string)
        .unwrap_or_default()
}

/// Read a Lottie file. It fails when the file uses anything the renderer lacks.
///
/// # Errors
///
/// [`ParseError::Json`] for text that is not JSON and [`ParseError::Unsupported`], with the full
/// report, for a file with findings.
pub fn parse(text: &str, palette: Palette) -> Result<Animation, ParseError> {
    let value: Value = serde_json::from_str(text)?;
    parse_value(&value, palette)
}

/// Like [`parse`], for a value that is already read.
///
/// # Errors
///
/// [`ParseError::Unsupported`] for a file with findings.
pub fn parse_value(value: &Value, palette: Palette) -> Result<Animation, ParseError> {
    match analyze(value, palette) {
        (Some(animation), report) if report.is_supported() => Ok(animation),
        (_, report) => Err(ParseError::Unsupported(Box::new(report))),
    }
}

/// Read a file and report everything in it. The animation is there only when there are no
/// findings.
#[must_use]
pub fn analyze(value: &Value, palette: Palette) -> (Option<Animation>, Report) {
    let mut parser = Parser {
        palette,
        report: Report::default(),
        path: Vec::new(),
        comp_ids: HashMap::new(),
        comp_edges: Vec::new(),
    };
    let animation = parser.animation(value);
    let animation = if parser.report.is_supported() {
        animation
    } else {
        None
    };
    (animation, parser.report)
}

/// Read the text of a file and report everything in it.
///
/// # Errors
///
/// A JSON error for text that cannot be read.
pub fn analyze_text(
    text: &str,
    palette: Palette,
) -> Result<(Option<Animation>, Report), serde_json::Error> {
    Ok(analyze(&serde_json::from_str(text)?, palette))
}

struct Parser {
    palette: Palette,
    report: Report,
    path: Vec<String>,
    comp_ids: HashMap<String, usize>,
    /// For every composition the compositions its layers use, to find cycles.
    comp_edges: Vec<Vec<usize>>,
}

/// A static transform: its matrix and its opacity.
struct Transform {
    matrix: Matrix,
    opacity: f64,
}

const ROOT_KEYS: &[&str] = &[
    "v", "fr", "ip", "op", "w", "h", "nm", "ddd", "assets", "layers", "markers", "props", "meta",
    "fonts", "chars", "slots",
];
const LAYER_KEYS: &[&str] = &[
    "ty",
    "ind",
    "nm",
    "ix",
    "cl",
    "ln",
    "ct",
    "mn",
    "tg",
    "ddd",
    "ao",
    "bm",
    "sr",
    "hd",
    "ip",
    "op",
    "st",
    "ks",
    "parent",
    "hasMask",
    "masksProperties",
    "tt",
    "td",
    "tp",
    "ef",
    "tm",
    "sy",
    "refId",
    "w",
    "h",
    "shapes",
    "xt",
    "cp",
    "t",
];
const TRANSFORM_KEYS: &[&str] = &[
    "a", "o", "p", "r", "s", "sk", "sa", "ty", "nm", "ix", "mn", "hd",
];
const GROUP_KEYS: &[&str] = &["ty", "it", "nm", "mn", "np", "cix", "bm", "ix", "hd"];
const PATH_KEYS: &[&str] = &["ty", "ks", "ind", "ix", "nm", "mn", "hd", "d", "cix", "bm"];
const FILL_KEYS: &[&str] = &["ty", "c", "o", "r", "bm", "nm", "mn", "hd", "ix", "cix"];
const MERGE_KEYS: &[&str] = &["ty", "mm", "nm", "mn", "hd", "ix", "cix", "bm"];

/// Names for the shape item types that the renderer lacks.
fn shape_feature(ty: &str) -> Option<&'static str> {
    Some(match ty {
        "st" => "stroke",
        "gf" => "gradient fill",
        "gs" => "gradient stroke",
        "rc" => "rectangle",
        "el" => "ellipse",
        "sr" => "polystar",
        "tm" => "trim paths",
        "rd" => "rounded corners",
        "pb" => "pucker and bloat",
        "zz" => "zig zag",
        "op" => "offset path",
        "rp" => "repeater",
        "tw" => "twist",
        "wg" => "wiggle paths",
        _ => return None,
    })
}

impl Parser {
    // ---- bookkeeping ----

    fn here(&self) -> String {
        format!("/{}", self.path.join("/"))
    }

    fn unsupported(&mut self, feature: impl Into<String>, detail: impl Into<String>) {
        let at = self.here();
        self.report.findings.push(Finding {
            feature: feature.into(),
            at,
            detail: detail.into(),
        });
    }

    fn malformed(&mut self, detail: impl Into<String>) {
        self.unsupported("malformed data", detail);
    }

    fn at<T>(&mut self, segment: impl ToString, read: impl FnOnce(&mut Self) -> T) -> T {
        self.path.push(segment.to_string());
        let result = read(self);
        self.path.pop();
        result
    }

    fn object<'a>(&mut self, value: &'a Value, what: &str) -> Option<&'a Map<String, Value>> {
        let object = value.as_object();
        if object.is_none() {
            self.malformed(format!("{what} is not an object"));
        }
        object
    }

    fn array<'a>(&mut self, value: &'a Value, what: &str) -> Option<&'a Vec<Value>> {
        let array = value.as_array();
        if array.is_none() {
            self.malformed(format!("{what} is not an array"));
        }
        array
    }

    fn unknown_keys(&mut self, object: &Map<String, Value>, known: &[&str], what: &str) {
        for key in object.keys() {
            if !known.contains(&key.as_str()) {
                self.unsupported(format!("unknown {what} field"), format!("key `{key}`"));
            }
        }
    }

    fn number(&mut self, object: &Map<String, Value>, key: &str) -> Option<f64> {
        match object.get(key) {
            None => {
                self.malformed(format!("`{key}` is missing"));
                None
            }
            Some(value) => self.as_number(value, key),
        }
    }

    fn number_or(&mut self, object: &Map<String, Value>, key: &str, default: f64) -> Option<f64> {
        match object.get(key) {
            None => Some(default),
            Some(value) => self.as_number(value, key),
        }
    }

    fn as_number(&mut self, value: &Value, key: &str) -> Option<f64> {
        let number = value.as_f64();
        if number.is_none() {
            self.malformed(format!("`{key}` is not a number"));
        }
        number
    }

    /// A flag that may be missing. lottie-web compares `hd` with `true`.
    fn flag(&mut self, object: &Map<String, Value>, key: &str) -> bool {
        match object.get(key) {
            None => false,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => {
                self.malformed(format!("`{key}` is not a boolean"));
                false
            }
        }
    }

    /// `bm`: 0 is allowed and is what makes lottie-web write the composite operation.
    /// Returns whether the key is there.
    fn blend_mode(&mut self, object: &Map<String, Value>) -> bool {
        let Some(value) = object.get("bm") else {
            return false;
        };
        match value.as_f64() {
            Some(0.0) => true,
            Some(mode) => {
                self.unsupported("blend mode", format!("bm is {}", code(mode)));
                false
            }
            None => {
                self.malformed("`bm` is not a number");
                false
            }
        }
    }

    // ---- static properties ----

    /// The `k` of a property that does not change over time.
    fn static_value<'a>(&mut self, property: &'a Value, what: &str) -> Option<&'a Value> {
        let object = self.object(property, what)?;
        let mut usable = true;
        for key in object.keys() {
            match key.as_str() {
                "a" | "k" | "ix" | "l" => {}
                "x" => {
                    self.unsupported("expression", what);
                    usable = false;
                }
                "sid" => {
                    self.unsupported("slot", what);
                    usable = false;
                }
                "s" => {
                    self.unsupported("separated dimensions", what);
                    usable = false;
                }
                other => {
                    self.unsupported("unknown property field", format!("{what}: key `{other}`"));
                    usable = false;
                }
            }
        }
        let Some(k) = object.get("k") else {
            if usable {
                self.malformed(format!("{what} has no `k`"));
            }
            return None;
        };
        let keyframed = k
            .as_array()
            .is_some_and(|items| items.first().is_some_and(Value::is_object));
        if keyframed {
            self.unsupported("animated property", what);
            return None;
        }
        usable.then_some(k)
    }

    fn static_number(&mut self, property: &Value, what: &str) -> Option<f64> {
        let k = self.static_value(property, what)?;
        let number = k.as_f64();
        if number.is_none() {
            self.malformed(format!("{what} is not a single number"));
        }
        number
    }

    /// A static list of numbers with at least `min` entries.
    fn static_numbers(&mut self, property: &Value, what: &str, min: usize) -> Option<Vec<f64>> {
        let k = self.static_value(property, what)?;
        let Some(items) = k.as_array() else {
            self.malformed(format!("{what} is not a list of numbers"));
            return None;
        };
        let numbers: Option<Vec<f64>> = items.iter().map(Value::as_f64).collect();
        match numbers {
            Some(numbers) if numbers.len() >= min => Some(numbers),
            _ => {
                self.malformed(format!("{what} is not a list of at least {min} numbers"));
                None
            }
        }
    }

    /// A vector property after `PropertyFactory`: each entry times `multiplier`, stored as `f32`.
    fn point(
        &mut self,
        object: &Map<String, Value>,
        key: &str,
        what: &str,
        multiplier: f64,
        default: [f64; 2],
    ) -> Option<[f64; 2]> {
        let Some(property) = object.get(key) else {
            return Some(default);
        };
        let numbers = self.static_numbers(property, what, 2)?;
        Some([f32r(numbers[0] * multiplier), f32r(numbers[1] * multiplier)])
    }

    // ---- transforms ----

    /// The static transform of a layer (`ks`) or a group (`tr`).
    fn transform(
        &mut self,
        object: &Map<String, Value>,
        opacity_required: bool,
    ) -> Option<Transform> {
        let anchor = self.point(object, "a", "anchor point", 1.0, [0.0, 0.0]);
        let position = self.point(object, "p", "position", 1.0, [0.0, 0.0]);
        let scale = self.point(object, "s", "scale", 0.01, [1.0, 1.0]);
        let rotation = match object.get("r") {
            None => Some(0.0),
            Some(property) => self
                .static_number(property, "rotation")
                .map(|degrees| degrees * DEG_TO_RADS),
        };
        let skew = match (object.get("sk"), object.get("sa")) {
            (None, None) => Some(None),
            (Some(skew), Some(axis)) => {
                let skew = self.static_number(skew, "skew");
                let axis = self.static_number(axis, "skew axis");
                match (skew, axis) {
                    (Some(skew), Some(axis)) => {
                        Some(Some((skew * DEG_TO_RADS, axis * DEG_TO_RADS)))
                    }
                    _ => None,
                }
            }
            _ => {
                self.malformed("`sk` and `sa` come as a pair");
                None
            }
        };
        let opacity = match object.get("o") {
            None if opacity_required => {
                self.malformed("`o` is missing");
                None
            }
            None => Some(1.0),
            Some(property) => self
                .static_number(property, "opacity")
                .map(|percent| percent * 0.01),
        };
        let (anchor, position, scale, rotation, skew, opacity) =
            (anchor?, position?, scale?, rotation?, skew?, opacity?);
        Some(Transform {
            matrix: property_matrix(anchor, scale, skew, rotation, position),
            opacity,
        })
    }

    // ---- shape items ----

    fn items(&mut self, value: &Value, top_level: bool) -> Option<Vec<Item>> {
        let list = self.array(value, "the shape list")?;
        let mut items = Vec::new();
        let mut complete = true;
        for (index, item) in list.iter().enumerate() {
            let read = self.at(index, |parser| parser.item(item, top_level));
            match read {
                Some(item) => items.push(item),
                None => complete = false,
            }
        }
        if !top_level {
            self.check_group_transform(list);
        }
        complete.then_some(items)
    }

    /// A group has one transform and it is the last item, as lottie-web exports it.
    fn check_group_transform(&mut self, list: &[Value]) {
        let is_transform = |item: &Value| item.get("ty").and_then(Value::as_str) == Some("tr");
        let count = list.iter().filter(|item| is_transform(item)).count();
        let last = list.last().is_some_and(is_transform);
        if count != 1 || !last {
            self.unsupported(
                "group without a trailing transform",
                format!("{count} transform(s), last item is a transform: {last}"),
            );
        }
    }

    fn item(&mut self, value: &Value, top_level: bool) -> Option<Item> {
        let object = self.object(value, "a shape item")?;
        let Some(ty) = object.get("ty").and_then(Value::as_str) else {
            self.malformed("shape item without a type");
            return None;
        };
        if let Some(feature) = shape_feature(ty) {
            self.unsupported(feature, format!("shape item `{ty}`"));
            return None;
        }
        if top_level && ty != "gr" {
            self.unsupported(
                "shape item outside a group",
                format!("shape item `{ty}` in the layer"),
            );
            return None;
        }
        match ty {
            "gr" => self.group(object),
            "sh" => self.path(object),
            "fl" => self.fill(object),
            "tr" => self.group_transform(object),
            "mm" => {
                self.unknown_keys(object, MERGE_KEYS, "merge paths");
                // Read and counted, but the canvas renderer does not apply it, so the scan says so.
                self.report.count("merge paths (no effect)");
                Some(Item::MergePaths)
            }
            other => {
                self.unsupported("unknown shape item", format!("type `{other}`"));
                None
            }
        }
    }

    fn group(&mut self, object: &Map<String, Value>) -> Option<Item> {
        self.unknown_keys(object, GROUP_KEYS, "group");
        self.blend_mode(object);
        if self.flag(object, "hd") {
            self.unsupported("hidden group", "lottie-web ignores hd on a group");
        }
        let Some(list) = object.get("it") else {
            self.malformed("group without `it`");
            return None;
        };
        self.report.count("group");
        let items = self.at("it", |parser| parser.items(list, false))?;
        Some(Item::Group(items))
    }

    fn group_transform(&mut self, object: &Map<String, Value>) -> Option<Item> {
        self.unknown_keys(object, TRANSFORM_KEYS, "transform");
        let transform = self.transform(object, true)?;
        self.report.count("group transform");
        Some(Item::Transform(GroupTransform {
            matrix: transform.matrix,
            opacity: transform.opacity,
        }))
    }

    fn fill(&mut self, object: &Map<String, Value>) -> Option<Item> {
        self.unknown_keys(object, FILL_KEYS, "fill");
        self.blend_mode(object);
        let hidden = self.flag(object, "hd");
        let color = match object.get("c") {
            Some(property) => self.static_numbers(property, "fill colour", 3),
            None => {
                self.malformed("fill without a colour");
                None
            }
        };
        let opacity = match object.get("o") {
            Some(property) => self
                .static_number(property, "fill opacity")
                .map(|percent| percent * 0.01),
            None => {
                self.malformed("fill without an opacity");
                None
            }
        };
        let rule = match object.get("r") {
            None => Some(FillRule::NonZero),
            Some(value) => self.as_number(value, "r").map(|rule| {
                if rule == 2.0 {
                    FillRule::EvenOdd
                } else {
                    FillRule::NonZero
                }
            }),
        };
        let (color, opacity, rule) = (color?, opacity?, rule?);
        self.report.count("fill");
        Some(Item::Fill(FillData {
            hidden,
            css: self.css_color(&color),
            opacity,
            rule,
        }))
    }

    /// `rgb(r,g,b)` the way lottie-web builds it: each channel times 255, stored as `f32`,
    /// then floored. The dark palette inverts each channel first.
    ///
    /// The channels print as integers, as JavaScript prints an integral number. That also keeps
    /// the float formatting code out of the page's WebAssembly. A channel beyond plus or minus
    /// 1e18 prints as 1e18. A real file holds 0 to 1.
    fn css_color(&self, color: &[f64]) -> String {
        let channel = |value: f64| {
            let value = if self.palette == Palette::Dark {
                1.0 - value
            } else {
                value
            };
            f32r(value * 255.0).floor().clamp(-1e18, 1e18) as i64
        };
        format!(
            "rgb({},{},{})",
            channel(color[0]),
            channel(color[1]),
            channel(color[2])
        )
    }

    fn path(&mut self, object: &Map<String, Value>) -> Option<Item> {
        self.unknown_keys(object, PATH_KEYS, "path");
        self.blend_mode(object);
        let hidden = self.flag(object, "hd");
        let Some(ks) = object.get("ks") else {
            self.malformed("path without `ks`");
            return None;
        };
        let k = self.at("ks", |parser| parser.static_value(ks, "path"))?;
        let (closed, vertices) = self.at("ks", |parser| parser.bezier(k))?;
        self.report.count("path");
        Some(Item::Path(PathData {
            hidden,
            closed,
            vertices,
        }))
    }

    /// The static bezier data. Tangents are stored relative to the vertex and become absolute in
    /// double arithmetic before the `f32` store, as lottie-web's `completeData` does.
    fn bezier(&mut self, k: &Value) -> Option<(bool, Vec<Vertex>)> {
        let object = self.object(k, "path data")?;
        let closed = self.flag(object, "c");
        let vertices = self.pairs(object, "v");
        let in_tangents = self.pairs(object, "i");
        let out_tangents = self.pairs(object, "o");
        let (vertices, in_tangents, out_tangents) = (vertices?, in_tangents?, out_tangents?);
        if in_tangents.len() != vertices.len() || out_tangents.len() != vertices.len() {
            self.malformed("`v`, `i` and `o` differ in length");
            return None;
        }
        let list = vertices
            .iter()
            .zip(&in_tangents)
            .zip(&out_tangents)
            .map(|((vertex, in_tangent), out_tangent)| Vertex {
                vertex: [vertex[0] as f32, vertex[1] as f32],
                in_tangent: [
                    (in_tangent[0] + vertex[0]) as f32,
                    (in_tangent[1] + vertex[1]) as f32,
                ],
                out_tangent: [
                    (out_tangent[0] + vertex[0]) as f32,
                    (out_tangent[1] + vertex[1]) as f32,
                ],
            })
            .collect();
        Some((closed, list))
    }

    fn pairs(&mut self, object: &Map<String, Value>, key: &str) -> Option<Vec<[f64; 2]>> {
        let Some(value) = object.get(key) else {
            self.malformed(format!("path data without `{key}`"));
            return None;
        };
        let list = self.array(value, key)?;
        let mut pairs = Vec::with_capacity(list.len());
        for entry in list {
            let pair = entry
                .as_array()
                .filter(|pair| pair.len() == 2)
                .and_then(|pair| Some([pair[0].as_f64()?, pair[1].as_f64()?]));
            match pair {
                Some(pair) => pairs.push(pair),
                None => {
                    self.malformed(format!(
                        "`{key}` holds an entry that is not a pair of numbers"
                    ));
                    return None;
                }
            }
        }
        Some(pairs)
    }

    // ---- layers ----

    fn layer(&mut self, value: &Value) -> Option<Layer> {
        let object = self.object(value, "a layer")?;
        self.unknown_keys(object, LAYER_KEYS, "layer");
        let ty = object.get("ty").and_then(Value::as_f64);
        let kind = match ty {
            Some(0.0) => Some(false),
            Some(4.0) => Some(true),
            Some(ty) => {
                self.unsupported(layer_type_name(ty), format!("layer type {}", code(ty)));
                None
            }
            None => {
                self.malformed("layer without a type");
                None
            }
        };
        self.layer_features(object);

        let in_point = self.number(object, "ip");
        let out_point = self.number(object, "op");
        let start = self.number(object, "st");
        let stretch = self.number_or(object, "sr", 1.0);
        let hidden = self.flag(object, "hd");
        let has_blend_mode = self.blend_mode(object);
        let transform = match object.get("ks") {
            Some(ks) => self.at("ks", |parser| parser.layer_transform(ks)),
            None => {
                self.malformed("layer without `ks`");
                None
            }
        };
        let content = match kind {
            Some(false) => self.comp_layer(object),
            Some(true) => self.shape_layer(object),
            None => None,
        };
        let (in_point, out_point, start, stretch, transform, content) = (
            in_point?, out_point?, start?, stretch?, transform?, content?,
        );
        self.report
            .count(if matches!(content, Content::Comp { .. }) {
                "precomposition layer"
            } else {
                "shape layer"
            });
        Some(Layer {
            in_point,
            out_point,
            start,
            // lottie-web divides by `sr`; a missing or zero value is read as 1.
            stretch: if stretch == 0.0 { 1.0 } else { stretch },
            hidden,
            has_blend_mode,
            matrix: transform.matrix,
            opacity: transform.opacity,
            content,
        })
    }

    /// Findings for the parts of a layer that the renderer lacks.
    fn layer_features(&mut self, object: &Map<String, Value>) {
        let nonzero = |key: &str| {
            object
                .get(key)
                .is_some_and(|value| value.as_f64() != Some(0.0))
        };
        if nonzero("ddd") {
            self.unsupported("3d layer", "ddd is set");
        }
        if nonzero("ao") {
            self.unsupported("auto-orient", "ao is set");
        }
        if object.contains_key("parent") {
            self.unsupported("parenting", "layer has a parent");
        }
        let has_mask = object.get("hasMask").and_then(Value::as_bool) == Some(true)
            || object
                .get("masksProperties")
                .and_then(Value::as_array)
                .is_some_and(|list| !list.is_empty());
        if has_mask {
            self.unsupported("mask", "layer has a mask");
        }
        if nonzero("tt") || nonzero("td") || object.contains_key("tp") {
            self.unsupported("track matte", "layer uses a matte");
        }
        if object
            .get("ef")
            .is_some_and(|value| value.as_array().is_none_or(|list| !list.is_empty()))
        {
            self.unsupported("effect", "layer has effects");
        }
        if object.contains_key("tm") {
            self.unsupported("time remap", "layer has `tm`");
        }
        if object
            .get("sy")
            .is_some_and(|value| value.as_array().is_none_or(|list| !list.is_empty()))
        {
            self.unsupported("layer style", "layer has styles");
        }
    }

    fn layer_transform(&mut self, ks: &Value) -> Option<Transform> {
        let object = self.object(ks, "the layer transform")?;
        let mut known: Vec<&str> = TRANSFORM_KEYS.to_vec();
        known.extend(["rx", "ry", "rz", "or", "px", "py", "pz"]);
        self.unknown_keys(object, &known, "layer transform");
        let three_dimensional = ["rx", "ry", "rz", "or", "px", "py", "pz"]
            .iter()
            .any(|key| object.contains_key(*key));
        if three_dimensional {
            self.unsupported(
                "3d transform",
                "the transform has 3D rotation or split position",
            );
            return None;
        }
        self.transform(object, false)
    }

    fn comp_layer(&mut self, object: &Map<String, Value>) -> Option<Content> {
        let ref_id = match object.get("refId").and_then(Value::as_str) {
            Some(id) => Some(id),
            None => {
                self.malformed("precomposition layer without `refId`");
                None
            }
        };
        let width = self.number(object, "w");
        let height = self.number(object, "h");
        if object.contains_key("shapes") {
            self.malformed("precomposition layer with `shapes`");
        }
        let (ref_id, width, height) = (ref_id?, width?, height?);
        let Some(&comp) = self.comp_ids.get(ref_id) else {
            self.malformed(format!("no composition named `{ref_id}`"));
            return None;
        };
        Some(Content::Comp {
            comp,
            width,
            height,
        })
    }

    fn shape_layer(&mut self, object: &Map<String, Value>) -> Option<Content> {
        if object.contains_key("refId") {
            self.malformed("shape layer with `refId`");
        }
        let Some(shapes) = object.get("shapes") else {
            self.malformed("shape layer without `shapes`");
            return None;
        };
        let items = self.at("shapes", |parser| parser.items(shapes, true))?;
        Some(Content::Shapes(build_styles(&items)))
    }

    fn layer_list(&mut self, value: &Value, comp: Option<usize>) -> Option<Vec<Layer>> {
        let list = self.array(value, "the layer list")?;
        let mut layers = Vec::with_capacity(list.len());
        let mut complete = true;
        for (index, layer) in list.iter().enumerate() {
            match self.at(index, |parser| parser.layer(layer)) {
                Some(layer) => {
                    if let (Content::Comp { comp: target, .. }, Some(owner)) =
                        (&layer.content, comp)
                    {
                        self.comp_edges[owner].push(*target);
                    }
                    layers.push(layer);
                }
                None => complete = false,
            }
        }
        complete.then_some(layers)
    }

    // ---- file ----

    fn animation(&mut self, value: &Value) -> Option<Animation> {
        let root = self.object(value, "the animation")?;
        self.unknown_keys(root, ROOT_KEYS, "animation");
        if root
            .get("ddd")
            .is_some_and(|value| value.as_f64() != Some(0.0))
        {
            self.unsupported("3d layer", "the animation is 3D");
        }
        self.text_features(root);
        let frame_rate = self.number(root, "fr");
        let in_point = self.number(root, "ip");
        let out_point = self.number(root, "op");
        let width = self.number(root, "w");
        let height = self.number(root, "h");
        if let (Some(fr), Some(ip), Some(op), Some(w), Some(h)) =
            (frame_rate, in_point, out_point, width, height)
            && (fr <= 0.0 || op <= ip || w <= 0.0 || h <= 0.0)
        {
            self.malformed("frame rate, size and length must be positive");
        }

        let comps = self.assets(root);
        let layers = match root.get("layers") {
            Some(layers) => self.at("layers", |parser| parser.layer_list(layers, None)),
            None => {
                self.malformed("the animation has no `layers`");
                None
            }
        };
        let comps = comps?;
        self.check_cycles();
        Some(Animation {
            frame_rate: frame_rate?,
            in_point: in_point?,
            out_point: out_point?,
            width: width?,
            height: height?,
            layers: layers?,
            comps,
        })
    }

    fn text_features(&mut self, root: &Map<String, Value>) {
        let fonts_used = root
            .get("fonts")
            .and_then(|fonts| fonts.get("list"))
            .and_then(Value::as_array)
            .is_some_and(|list| !list.is_empty());
        let chars_used = root
            .get("chars")
            .and_then(Value::as_array)
            .is_some_and(|list| !list.is_empty());
        if fonts_used || chars_used {
            self.unsupported("text", "the animation has fonts or glyphs");
        }
        if root
            .get("slots")
            .is_some_and(|slots| slots.as_object().is_none_or(|slots| !slots.is_empty()))
        {
            self.unsupported("slot", "the animation has slots");
        }
    }

    /// The precompositions of `assets`, in file order.
    fn assets(&mut self, root: &Map<String, Value>) -> Option<Vec<Comp>> {
        let Some(assets) = root.get("assets") else {
            return Some(Vec::new());
        };
        let list = self.at("assets", |parser| parser.array(assets, "`assets`"))?;
        // Names first, so that a layer can use a composition that comes later in the file.
        let mut complete = true;
        for (index, asset) in list.iter().enumerate() {
            let id = asset.get("id").and_then(Value::as_str);
            if let (Some(id), true) = (id, asset.get("layers").is_some()) {
                let comp_index = self.comp_edges.len();
                if self.comp_ids.insert(id.to_owned(), comp_index).is_some() {
                    self.path.push("assets".to_owned());
                    self.at(index, |parser| {
                        parser.malformed(format!("duplicate id `{id}`"))
                    });
                    self.path.pop();
                    complete = false;
                }
                self.comp_edges.push(Vec::new());
            }
        }
        let mut comps = Vec::new();
        for (index, asset) in list.iter().enumerate() {
            let read = self.at("assets", |parser| {
                parser.at(index, |parser| parser.asset(asset))
            });
            match read {
                Some(Some(comp)) => comps.push(comp),
                Some(None) => {}
                None => complete = false,
            }
        }
        complete.then_some(comps)
    }

    /// One asset. `Some(None)` is an asset that is read and not a composition.
    fn asset(&mut self, value: &Value) -> Option<Option<Comp>> {
        let object = self.object(value, "an asset")?;
        let Some(id) = object.get("id").and_then(Value::as_str) else {
            self.malformed("asset without an id");
            return None;
        };
        if object.contains_key("p") || object.contains_key("u") || object.contains_key("e") {
            self.unsupported("image asset", "an asset with an image");
            return None;
        }
        let Some(layers) = object.get("layers") else {
            self.malformed("asset that is neither a composition nor an image");
            return None;
        };
        self.unknown_keys(object, &["id", "layers", "nm", "fr", "xt"], "asset");
        let Some(&comp_index) = self.comp_ids.get(id) else {
            self.malformed(format!("composition `{id}` is not registered"));
            return None;
        };
        self.report.count("precomposition");
        let layers = self.at("layers", |parser| {
            parser.layer_list(layers, Some(comp_index))
        })?;
        Some(Some(Comp { layers }))
    }

    /// A precomposition that contains itself, directly or through others, cannot be drawn.
    fn check_cycles(&mut self) {
        let count = self.comp_edges.len();
        let mut state = vec![0_u8; count];
        for start in 0..count {
            if state[start] == 0 && self.has_cycle(start, &mut state) {
                self.unsupported("precomposition cycle", "a precomposition contains itself");
                return;
            }
        }
    }

    fn has_cycle(&self, comp: usize, state: &mut [u8]) -> bool {
        state[comp] = 1;
        for &next in &self.comp_edges[comp] {
            if state[next] == 1 || (state[next] == 0 && self.has_cycle(next, state)) {
                return true;
            }
        }
        state[comp] = 2;
        false
    }
}

fn layer_type_name(ty: f64) -> String {
    match ty {
        1.0 => "solid layer".to_owned(),
        2.0 => "image layer".to_owned(),
        3.0 => "null layer".to_owned(),
        5.0 => "text layer".to_owned(),
        6.0 => "audio layer".to_owned(),
        13.0 => "camera layer".to_owned(),
        15.0 => "footage layer".to_owned(),
        other => format!("layer type {}", code(other)),
    }
}

/// A type code or blend mode for a message. These are small integers. Printing a `f64` pulls the
/// float formatting code into the page's WebAssembly, about 12 KB for a message that only names a
/// code, so a value that is not an integer gets a word.
fn code(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        (value as i64).to_string()
    } else {
        "not an integer".to_owned()
    }
}
