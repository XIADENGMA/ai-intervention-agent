//! Replays `contract/vectors/ui_images_tile.json`, recorded from `dom-security.js` by
//! `tools/golden/js/ui_images_tile.mjs`.
//!
//! A case is an item and whether it is loading. The recording holds the tile that
//! `DOMSecurity.createImagePreview` built: each element with its tag, id, class, text, source,
//! alt and attributes, and for each element with a handler, the calls that the handler made when
//! it ran. The replay builds the tile with `tile`, turns it into the same form, and runs the click
//! of each node as the page would, with `open_arguments` for the thumbnail and the id for the
//! remove button.

mod common;

use std::sync::OnceLock;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::image_rules::{Click, Item, Node, Words, open_arguments, tile};
use aiia_ui_core::jscompat;
use common::{canon, cases, num, text};
use serde_json::{Map, Value, json};

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| vectors::load("ui_images_tile").expect("load vectors"))
}

/// The `t` and the number format of the recorder: `key{name=value,...}` with the names in order,
/// and `n(value;digits)`.
struct Recorded;

impl Words for Recorded {
    fn t(&self, key: &str, params: &[(&str, &str)]) -> String {
        if params.is_empty() {
            return key.to_owned();
        }
        let mut params = params.to_vec();
        params.sort_by_key(|(name, _)| *name);
        let inner: Vec<String> = params
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        format!("{key}{{{}}}", inner.join(","))
    }

    fn number(&self, value: f64, max_fraction_digits: u32) -> String {
        format!(
            "n({};{max_fraction_digits})",
            jscompat::number_to_string(value)
        )
    }
}

fn is_undefined(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|map| map.contains_key("$undefined"))
}

fn item(value: &Value) -> Item<String> {
    let optional = |value: &Value| (!is_undefined(value)).then(|| text(value));
    Item {
        id: match &value["id"] {
            Value::Number(_) => jscompat::number_to_string(num(&value["id"])),
            other => text(other),
        },
        name: text(&value["name"]),
        size: num(&value["size"]),
        preview_url: optional(&value["previewUrl"]),
        base64: optional(&value["base64"]),
        ..Item::default()
    }
}

/// The form of the recording: the tree, with what each handler called.
fn dump(node: &Node, item: &Item<String>) -> Value {
    let mut out = Map::new();
    out.insert("tag".to_owned(), json!(node.tag));
    if let Some(id) = &node.id {
        out.insert("id".to_owned(), json!(id));
    }
    if let Some(class) = node.class {
        out.insert("class".to_owned(), json!(class));
    }
    if let Some(text) = &node.text {
        out.insert("text".to_owned(), json!(text));
    }
    if let Some(src) = &node.src {
        out.insert("src".to_owned(), json!(src));
    }
    if let Some(alt) = &node.alt {
        out.insert("alt".to_owned(), json!(alt));
    }
    if !node.attrs.is_empty() {
        let attrs: Map<String, Value> = node
            .attrs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), json!(value)))
            .collect();
        out.insert("attrs".to_owned(), Value::Object(attrs));
    }
    if let Some(click) = node.click {
        let call = match click {
            Click::Open => {
                let args = open_arguments(item);
                json!(["openImageModal", args.src, args.name, args.size])
            }
            Click::Remove => json!(["removeImage", item.id]),
        };
        out.insert("click".to_owned(), json!([[call]]));
    }
    if !node.children.is_empty() {
        let children: Vec<Value> = node
            .children
            .iter()
            .map(|child| dump(child, item))
            .collect();
        out.insert("children".to_owned(), Value::Array(children));
    }
    Value::Object(out)
}

#[test]
fn a_tile_is_built_as_create_image_preview_builds_it() {
    let mut replay = Replay::new();
    for case in cases(data(), "cases") {
        let item = item(&case["item"]);
        let loading = case["loading"].as_bool().expect("loading");
        let built = tile(&item, loading, &Recorded);
        replay.check(
            &text(&case["name"]),
            &case["item"],
            &canon(&dump(&built, &item)),
            &canon(&case["tile"]),
        );
    }
    assert!(cases(data(), "cases").len() > 150);
    replay.finish("ui_images_tile");
}
