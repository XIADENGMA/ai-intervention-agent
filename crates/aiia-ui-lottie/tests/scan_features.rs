//! The scan names every feature that the renderer lacks.
//!
//! Each case is a small hand-made file: a square in a group, made unsupported in exactly one way.
//! The scan must say which feature it is. The square itself must pass, so that a case cannot fail
//! for another reason.

use aiia_ui_lottie::{Palette, analyze, analyze_text};
use serde_json::{Value, json};

fn square() -> Value {
    json!({
        "v": "5.12.1", "fr": 12, "ip": 0, "op": 12, "w": 100, "h": 100, "ddd": 0,
        "assets": [],
        "layers": [{
            "ty": 4, "ind": 1, "nm": "square", "ip": 0, "op": 12, "st": 0, "sr": 1,
            "ks": {
                "o": {"a": 0, "k": 100}, "r": {"a": 0, "k": 0},
                "p": {"a": 0, "k": [50, 50, 0]}, "a": {"a": 0, "k": [0, 0, 0]},
                "s": {"a": 0, "k": [100, 100, 100]}
            },
            "shapes": [{
                "ty": "gr",
                "it": [
                    {"ty": "sh", "ks": {"a": 0, "k": {
                        "c": true,
                        "v": [[0, 0], [10, 0], [10, 10], [0, 10]],
                        "i": [[0, 0], [0, 0], [0, 0], [0, 0]],
                        "o": [[0, 0], [0, 0], [0, 0], [0, 0]]
                    }}},
                    {"ty": "fl", "c": {"a": 0, "k": [1, 0, 0, 1]}, "o": {"a": 0, "k": 100}},
                    {"ty": "tr", "o": {"a": 0, "k": 100}}
                ]
            }]
        }]
    })
}

type Patch = fn(&mut Value);

/// Put a shape item in front of the group's transform.
fn item(value: &mut Value, new: Value) {
    let items = value["layers"][0]["shapes"][0]["it"]
        .as_array_mut()
        .expect("the square has items");
    let at = items.len() - 1;
    items.insert(at, new);
}

fn layer(value: &mut Value, key: &str, new: Value) {
    value["layers"][0][key] = new;
}

fn layer_type(value: &mut Value, ty: u32) {
    layer(value, "ty", json!(ty));
}

fn comp(layers: Value) -> Value {
    json!({"id": "c", "layers": layers})
}

/// One unsupported feature per row: the name that the scan must give and how to make it.
const CASES: &[(&str, Patch)] = &[
    ("animated property", |v| {
        v["layers"][0]["ks"]["o"] =
            json!({"a": 1, "k": [{"t": 0, "s": [100]}, {"t": 6, "s": [0]}]});
    }),
    ("expression", |v| {
        v["layers"][0]["ks"]["o"] = json!({"a": 0, "k": 100, "x": "time"});
    }),
    ("slot", |v| {
        v["layers"][0]["ks"]["o"] = json!({"a": 0, "k": 100, "sid": "opacity"});
    }),
    ("slot", |v| {
        v["slots"] = json!({"opacity": {"p": {"a": 0, "k": 100}}})
    }),
    ("separated dimensions", |v| {
        v["layers"][0]["ks"]["p"] =
            json!({"s": true, "x": {"a": 0, "k": 50}, "y": {"a": 0, "k": 50}});
    }),
    ("unknown property field", |v| {
        v["layers"][0]["ks"]["o"] = json!({"a": 0, "k": 100, "zzz": 1});
    }),
    ("stroke", |v| {
        item(
            v,
            json!({"ty": "st", "c": {"a": 0, "k": [0, 0, 0, 1]}, "o": {"a": 0, "k": 100}, "w": {"a": 0, "k": 2}}),
        );
    }),
    ("gradient fill", |v| item(v, json!({"ty": "gf"}))),
    ("gradient stroke", |v| item(v, json!({"ty": "gs"}))),
    ("rectangle", |v| item(v, json!({"ty": "rc"}))),
    ("ellipse", |v| item(v, json!({"ty": "el"}))),
    ("polystar", |v| item(v, json!({"ty": "sr"}))),
    ("trim paths", |v| item(v, json!({"ty": "tm"}))),
    ("rounded corners", |v| item(v, json!({"ty": "rd"}))),
    ("pucker and bloat", |v| item(v, json!({"ty": "pb"}))),
    ("zig zag", |v| item(v, json!({"ty": "zz"}))),
    ("offset path", |v| item(v, json!({"ty": "op"}))),
    ("repeater", |v| item(v, json!({"ty": "rp"}))),
    ("twist", |v| item(v, json!({"ty": "tw"}))),
    ("wiggle paths", |v| item(v, json!({"ty": "wg"}))),
    ("unknown shape item", |v| item(v, json!({"ty": "zz9"}))),
    ("hidden group", |v| {
        v["layers"][0]["shapes"][0]["hd"] = json!(true)
    }),
    ("group without a trailing transform", |v| {
        let items = v["layers"][0]["shapes"][0]["it"]
            .as_array_mut()
            .expect("items");
        items.pop();
    }),
    ("shape item outside a group", |v| {
        v["layers"][0]["shapes"] =
            json!([{"ty": "fl", "c": {"a": 0, "k": [1, 0, 0, 1]}, "o": {"a": 0, "k": 100}}]);
    }),
    ("mask", |v| layer(v, "hasMask", json!(true))),
    ("mask", |v| {
        layer(v, "masksProperties", json!([{"mode": "a"}]))
    }),
    ("track matte", |v| layer(v, "tt", json!(1))),
    ("track matte", |v| layer(v, "td", json!(1))),
    ("effect", |v| layer(v, "ef", json!([{"ty": 5}]))),
    ("time remap", |v| layer(v, "tm", json!({"a": 0, "k": 0}))),
    ("layer style", |v| layer(v, "sy", json!([{"ty": 0}]))),
    ("parenting", |v| layer(v, "parent", json!(2))),
    ("3d layer", |v| layer(v, "ddd", json!(1))),
    ("3d layer", |v| v["ddd"] = json!(1)),
    ("3d transform", |v| {
        v["layers"][0]["ks"]["rx"] = json!({"a": 0, "k": 10})
    }),
    ("auto-orient", |v| layer(v, "ao", json!(1))),
    ("blend mode", |v| layer(v, "bm", json!(2))),
    ("unknown layer field", |v| layer(v, "zzz", json!(1))),
    ("solid layer", |v| layer_type(v, 1)),
    ("image layer", |v| layer_type(v, 2)),
    ("null layer", |v| layer_type(v, 3)),
    ("text layer", |v| layer_type(v, 5)),
    ("audio layer", |v| layer_type(v, 6)),
    ("camera layer", |v| layer_type(v, 13)),
    ("footage layer", |v| layer_type(v, 15)),
    ("text", |v| {
        v["fonts"] = json!({"list": [{"fFamily": "Arial"}]})
    }),
    ("text", |v| v["chars"] = json!([{"ch": "A"}])),
    ("image asset", |v| {
        v["assets"] = json!([{"id": "image_0", "w": 10, "h": 10, "u": "", "p": "img.png", "e": 0}]);
    }),
    ("precomposition cycle", |v| {
        v["assets"] = json!([comp(json!([{
            "ty": 0, "refId": "c", "ip": 0, "op": 12, "st": 0, "w": 10, "h": 10,
            "ks": {"o": {"a": 0, "k": 100}, "r": {"a": 0, "k": 0}, "p": {"a": 0, "k": [0, 0, 0]},
                   "a": {"a": 0, "k": [0, 0, 0]}, "s": {"a": 0, "k": [100, 100, 100]}}
        }]))]);
        v["layers"][0] = v["assets"][0]["layers"][0].clone();
    }),
    ("malformed data", |v| v["fr"] = json!("fast")),
    ("malformed data", |v| v["op"] = json!(0)),
    ("malformed data", |v| {
        v.as_object_mut().expect("object").remove("layers");
    }),
    ("unknown animation field", |v| v["zzz"] = json!(1)),
];

#[test]
fn the_square_passes_and_has_something_to_count() {
    let (animation, report) = analyze(&square(), Palette::Light);
    assert!(report.is_supported(), "{:?}", report.findings);
    assert!(animation.is_some());
    for feature in ["shape layer", "group", "path", "fill", "group transform"] {
        assert!(report.features.contains_key(feature), "{feature}");
    }
}

#[test]
fn every_unsupported_feature_is_named() {
    let mut missed = Vec::new();
    for (index, (feature, patch)) in CASES.iter().enumerate() {
        let mut value = square();
        patch(&mut value);
        let (animation, report) = analyze(&value, Palette::Light);
        if report.is_supported()
            || animation.is_some()
            || !report.unsupported().contains_key(feature)
        {
            missed.push(format!("#{index} {feature}: {:?}", report.unsupported()));
        }
    }
    assert!(missed.is_empty(), "{}", missed.join("\n"));
}

#[test]
fn text_that_is_not_json_is_an_error_and_not_a_report() {
    assert!(analyze_text("{not json", Palette::Light).is_err());
    assert!(analyze_text("", Palette::Light).is_err());
}

#[test]
fn a_file_that_is_not_an_object_is_malformed() {
    for text in ["[]", "7", "null", "\"x\""] {
        let (animation, report) = analyze_text(text, Palette::Light).expect("valid JSON");
        assert!(animation.is_none(), "{text}");
        assert!(
            report.unsupported().contains_key("malformed data"),
            "{text}"
        );
    }
}
