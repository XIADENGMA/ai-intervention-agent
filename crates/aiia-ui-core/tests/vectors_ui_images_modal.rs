//! Replays `contract/vectors/ui_images_modal.json.gz`, recorded from `image-upload.js` by
//! `tools/golden/js/ui_images_modal.mjs`.
//!
//! Each script is a list of steps that the real page code took in one Node context: a view that
//! opens or closes, a key, a click, a `load` of the image, a focus that moves, an element that
//! leaves the page. The replay plays the same steps against `Modal` and a stand-in page, and
//! compares three things after each: the writes that the page took in order, what the step
//! returned, and the state of the modal and of the elements.
//!
//! The two keydown listeners are on the document only while the view is open, so a key reaches
//! `Modal::on_key` only then, as it reaches the page code.

mod common;

use std::collections::HashSet;
use std::sync::OnceLock;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::image_rules::{Modal, ModalHost, Open, Pixels, Source, Words};
use aiia_ui_core::jscompat;
use common::{canon, cases, num, text};
use serde_json::{Value, json};

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| vectors::load("ui_images_modal").expect("load vectors"))
}

/// The `t` and the number format of the recorder.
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

/// The page of the recorder, as far as the view touches it. An element is named by its role.
struct Page {
    log: Vec<Value>,
    modal_in_page: bool,
    image_in_page: bool,
    info_in_page: bool,
    shown: bool,
    hidden: Option<String>,
    src: Option<String>,
    alt: Option<String>,
    info: Option<String>,
    active: String,
    gone: HashSet<String>,
    key_listeners: Vec<&'static str>,
    pixels: Pixels,
    pending_loads: Vec<(u64, String)>,
}

impl Page {
    fn new() -> Self {
        Page {
            log: Vec::new(),
            modal_in_page: true,
            image_in_page: true,
            info_in_page: true,
            shown: false,
            hidden: None,
            src: None,
            alt: None,
            info: None,
            active: "opener".to_owned(),
            gone: HashSet::new(),
            key_listeners: Vec::new(),
            pixels: Pixels {
                complete: false,
                width: 0.0,
                height: 0.0,
            },
            pending_loads: Vec::new(),
        }
    }

    fn part(&mut self, name: &str, present: bool) {
        match name {
            "modal" => self.modal_in_page = present,
            "image" => self.image_in_page = present,
            "info" => self.info_in_page = present,
            other => panic!("unknown part {other}"),
        }
    }
}

impl ModalHost<String> for Page {
    fn has_parts(&self) -> bool {
        self.modal_in_page && self.image_in_page && self.info_in_page
    }

    fn is_shown(&self) -> bool {
        self.shown
    }

    fn set_image(&mut self, src: &str, alt: &str) {
        self.log.push(json!(["set", "image", "src", src]));
        self.src = Some(src.to_owned());
        self.log.push(json!(["set", "image", "alt", alt]));
        self.alt = Some(alt.to_owned());
    }

    fn set_caption(&mut self, text: &str) {
        self.log.push(json!(["set", "info", "text", text]));
        self.info = Some(text.to_owned());
    }

    fn pixels(&self) -> Pixels {
        self.pixels
    }

    fn listen_load(&mut self, serial: u64, label: &str) {
        self.log.push(json!(["listen", "image", "load"]));
        self.pending_loads.push((serial, label.to_owned()));
    }

    fn active_element(&self) -> Option<String> {
        Some(self.active.clone())
    }

    fn show(&mut self) {
        self.log.push(json!(["removeAttr", "modal", "hidden"]));
        self.hidden = None;
        self.log.push(json!(["classAdd", "modal", "show"]));
        self.shown = true;
    }

    fn hide(&mut self) -> bool {
        if !self.modal_in_page {
            return false;
        }
        self.log.push(json!(["classRemove", "modal", "show"]));
        self.shown = false;
        self.log.push(json!(["setAttr", "modal", "hidden", ""]));
        self.hidden = Some(String::new());
        true
    }

    fn attach_keys(&mut self) {
        for name in ["handleModalKeydown", "_imageModalTabTrapHandler"] {
            self.log
                .push(json!(["listen", "document", "keydown", name]));
            self.key_listeners.push(name);
        }
    }

    fn detach_keys(&mut self) {
        for name in ["handleModalKeydown", "_imageModalTabTrapHandler"] {
            self.log
                .push(json!(["unlisten", "document", "keydown", name]));
            self.key_listeners.retain(|have| *have != name);
        }
    }

    fn has_close_button(&self) -> bool {
        true
    }

    fn focus_close_button(&mut self) {
        self.log.push(json!(["focus", "close"]));
        self.active = "close".to_owned();
    }

    fn prevent_default(&mut self) {
        self.log.push(json!(["preventDefault"]));
    }

    fn clear_image_src(&mut self) {
        if self.image_in_page {
            self.log.push(json!(["removeAttr", "image", "src"]));
            self.src = None;
        }
    }

    fn in_document(&self, element: &String) -> bool {
        !self.gone.contains(element)
    }

    fn focus(&mut self, element: &String) {
        self.log.push(json!(["focus", element]));
        self.active = element.clone();
    }
}

fn size_of(op: &Value) -> Option<f64> {
    match op.get("size")? {
        value @ (Value::Number(_) | Value::Object(_)) => Some(num(value)),
        _ => None,
    }
}

fn source_of(op: &Value) -> Source {
    let named = op.get("source").and_then(Value::as_str);
    let optioned = op
        .get("options")
        .and_then(|options| options.get("source"))
        .and_then(Value::as_str);
    if named == Some("prompt") || optioned == Some("prompt") {
        Source::Prompt
    } else {
        Source::Attached
    }
}

fn pixels_of(natural: &Value) -> Pixels {
    Pixels {
        complete: natural["complete"].as_bool().expect("complete"),
        width: num(&natural["width"]),
        height: num(&natural["height"]),
    }
}

/// Plays one step. The result is what the function gave back, if it gives one.
fn play(page: &mut Page, modal: &mut Modal<String>, op: &Value) -> Option<Value> {
    let name = op["op"].as_str().expect("an op");
    match name {
        "open" => {
            page.pixels = op.get("natural").map_or(
                Pixels {
                    complete: false,
                    width: 0.0,
                    height: 0.0,
                },
                pixels_of,
            );
            let src = text(&op["src"]);
            let label = text(&op["name"]);
            let opened = modal.open(
                Open {
                    src: &src,
                    name: &label,
                    size: size_of(op),
                    source: source_of(op),
                },
                page,
                &Recorded,
            );
            Some(json!(opened))
        }
        "close" => Some(json!(modal.close(page))),
        "from_prompt" => Some(json!(modal.close_from_prompt(page))),
        "key" => {
            if !page.key_listeners.is_empty() {
                modal.on_key(op["key"].as_str().expect("a key"), page);
            }
            None
        }
        "click" => {
            match op["target"].as_str().expect("a target") {
                // The handler compares the target with `getElementById("image-modal")`, which is
                // nothing when the modal has left the page.
                "modal" => modal.on_click(page.modal_in_page, page),
                "close" => {
                    modal.close(page);
                }
                _ => modal.on_click(false, page),
            }
            None
        }
        "load" => {
            page.pixels = pixels_of(&op["natural"]);
            for (serial, label) in std::mem::take(&mut page.pending_loads) {
                modal.on_load(serial, &label, page, &Recorded);
            }
            None
        }
        "focus" => {
            let target = op["target"].as_str().expect("a target");
            page.active = if target == "closeButton" {
                "close"
            } else {
                target
            }
            .to_owned();
            None
        }
        "detach" => {
            page.gone
                .insert(op["target"].as_str().expect("a target").to_owned());
            None
        }
        "attach" => {
            page.gone.remove(op["target"].as_str().expect("a target"));
            None
        }
        "remove_part" => {
            page.part(op["part"].as_str().expect("a part"), false);
            None
        }
        "restore_part" => {
            page.part(op["part"].as_str().expect("a part"), true);
            None
        }
        other => panic!("unknown op {other}"),
    }
}

fn state(page: &Page, modal: &Modal<String>) -> Value {
    json!({
        "shown": page.shown,
        "hidden": page.hidden,
        "src": page.src,
        "alt": page.alt,
        "info": page.info,
        "active": page.active,
        "serial": modal.serial(),
        "source": match modal.source() {
            Source::Attached => "",
            Source::Prompt => "prompt",
        },
        "attached": modal.keys_attached(),
        "keyListeners": page.key_listeners,
        "previous": modal.previous(),
        "loadListeners": page.pending_loads.len(),
    })
}

#[test]
fn the_view_does_what_the_page_does_in_every_recorded_script() {
    let mut replay = Replay::new();
    let mut steps = 0usize;
    for script in cases(data(), "scripts") {
        let name = text(&script["name"]);
        // The page wires the background and the close button once, whatever number of times its
        // start runs. The page crate does the same and the browser test checks it.
        assert_eq!(
            script["wiring"],
            json!({
                "modal": ["click:_imageModalBackgroundClickHandler"],
                "close": ["click:closeImageModal"],
                "inited": "1",
            }),
            "{name}"
        );
        let mut page = Page::new();
        let mut modal: Modal<String> = Modal::new();
        for (index, step) in script["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .enumerate()
        {
            page.log.clear();
            let ret = play(&mut page, &mut modal, &step["op"]).unwrap_or(Value::Null);
            let got = json!({
                "effects": page.log,
                "ret": ret,
                "after": state(&page, &modal),
            });
            let want = json!({
                "effects": step["effects"],
                "ret": step["ret"],
                "after": step["after"],
            });
            replay.check(
                &format!("{name}, step {index}"),
                &step["op"],
                &canon(&got),
                &canon(&want),
            );
            steps += 1;
        }
    }
    assert!(steps > 1_800, "the file holds {steps} steps");
    replay.finish("ui_images_modal");
}
