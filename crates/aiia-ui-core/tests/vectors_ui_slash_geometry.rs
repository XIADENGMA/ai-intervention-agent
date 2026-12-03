//! Replays `contract/vectors/ui_slash_geometry.json`, recorded from `slash-commands.js` by
//! `tools/golden/js/ui_slash_geometry.mjs`.
//!
//! `place` holds what `position()` wrote to the list for a rectangle of the answer box, a window
//! and a visual viewport. `reveal` holds the scroll position of the list after each Arrow key.
//! The replay of `reveal` walks the same rows with the picker of `aiia_ui_core::slash::picker`
//! and calls `slash_geometry::reveal` the way the page does. The real layout is in the browser
//! rows of `tools/browser/s5_composer.mjs`.

mod common;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::slash::picker::Picker;
use aiia_ui_core::slash::{Item, normalize_items};
use aiia_ui_core::slash_geometry::{Anchor, Place, Rect, Viewport, place, reveal};
use common::{canon, cases, num};
use serde_json::{Value, json};

fn load() -> Value {
    vectors::load("ui_slash_geometry").expect("load vectors")
}

fn px(value: i64) -> String {
    format!("{value}px")
}

/// The style that the recorder read back from the list, or null when the list closed.
fn style_of(place: &Place) -> Value {
    match place {
        Place::Close => Value::Null,
        Place::Open(got) => {
            let (top, bottom) = match got.anchor {
                Anchor::Below { top } => (px(top), "auto".to_owned()),
                Anchor::Above { bottom } => ("auto".to_owned(), px(bottom)),
            };
            json!({
                "left": px(got.left),
                "width": px(got.width),
                "maxHeight": px(got.max_height),
                "top": top,
                "bottom": bottom,
            })
        }
    }
}

#[test]
fn the_list_lands_where_position_puts_it() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "place") {
        let input = &case["input"];
        let rect = &input["rect"];
        let rect = Rect::from_size(
            num(&rect["left"]),
            num(&rect["top"]),
            num(&rect["width"]),
            num(&rect["height"]),
        );
        let window = &input["window"];
        let viewport = match &input["viewport"] {
            Value::Null => Viewport::window(num(&window["width"]), num(&window["height"])),
            view => Viewport {
                left: num(&view["left"]),
                top: num(&view["top"]),
                width: num(&view["width"]),
                height: num(&view["height"]),
            },
        };
        let got = place(&rect, &viewport, num(&input["client_height"]));
        let open = matches!(got, Place::Open(_));
        replay.check(
            "place",
            input,
            &canon(&json!({ "open": open, "style": style_of(&got) })),
            &canon(&json!({ "open": case["open"], "style": case["style"] })),
        );
    }
    replay.finish("ui_slash_geometry place");
}

/// The list as the recorder builds it: twelve skills `re00` to `re11`, all found by `/re`.
fn twelve() -> Vec<Item> {
    let skills: Vec<Value> = (0..12)
        .map(|index| {
            let name = format!("re{index:02}");
            json!({ "insert": name, "name": name })
        })
        .collect();
    normalize_items(&Value::Array(skills))
}

#[test]
fn a_run_of_arrow_keys_scrolls_the_list_like_reveal_row() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "reveal") {
        let input = &case["input"];
        let row_height = num(&input["row_height"]);
        let gap = num(&input["gap"]);
        let first_top = num(&input["first_top"]);
        let client_height = num(&input["client_height"]);
        let mut scroll_top = num(&input["scroll_top"]);

        let mut picker = Picker::new();
        picker.finish_load(
            aiia_ui_core::slash::picker::LoadResult::Items(twelve()),
            1.0,
        );
        let field = aiia_ui_core::slash::picker::Field {
            id: 1,
            is_slash_textarea: true,
            disabled: false,
            read_only: false,
            value: "/re",
            selection_start: 3,
            selection_end: 3,
        };
        picker.update(&field, 2.0);
        assert_eq!(picker.rows().len(), case["rows"].as_u64().unwrap() as usize);

        let mut got = Vec::new();
        for step in input["keys"].as_array().expect("keys") {
            let key = aiia_ui_core::slash::picker::Key {
                key: step.as_str().expect("key"),
                shift: false,
                alt: false,
                ctrl: false,
                meta: false,
                is_composing: false,
                key_code: 0,
            };
            let outcome = picker.key(&key, Some(&field));
            if outcome.reveal {
                let index = picker.active_index() as f64;
                let top = first_top + index * (row_height + gap);
                if let Some(next) = reveal(top, row_height, scroll_top, client_height) {
                    scroll_top = next;
                }
            }
            got.push(json!({
                "key": step,
                "active": picker.active_index(),
                "scroll_top": aiia_ui_core::jscompat::json_number(scroll_top),
            }));
        }
        replay.check(
            "reveal",
            input,
            &canon(&Value::Array(got)),
            &canon(&case["steps"]),
        );
    }
    replay.finish("ui_slash_geometry reveal");
}
