//! Replays `contract/vectors/ui_images_list.json.gz`, recorded from `image-upload.js` by
//! `tools/golden/js/ui_images_list.mjs`.
//!
//! Each script is a list of steps that the real page code took in one Node context: a file taken
//! in, a compression that ends, a picture removed, a task switch that parks and restores the
//! composer, an answer that waits. The replay plays the same steps against `Composer` and
//! compares four things after each: the calls that the list made on the page in order, what the
//! step returned, what the wait gave, and the composer and the parked lists item by item.
//!
//! The stand-in page answers `createObjectURL` as the recorder does: `blob:l1`, `blob:l2`, and so
//! on, or nothing when the script made the next call fail. The wait of an answer is checked with
//! `Wait`, which the page uses as well. The ten seconds of the wait are the page's timer, and the
//! page tests check them with a manual scheduler.

mod common;

use std::collections::HashMap;
use std::sync::OnceLock;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::i18n::Params;
use aiia_ui_core::image_rules::{
    Composer, Entry, FileMeta, Item, ListHost, PickedFile, Processed, Wait, with_file,
};
use common::{canon, cases, num, text};
use serde_json::{Value, json};

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| vectors::load("ui_images_list").expect("load vectors"))
}

/// The `t` of the recorder: the key, and the arguments in the order of their names.
fn say(key: &str, params: Option<&Params>) -> String {
    let Some(params) = params else {
        return key.to_owned();
    };
    let inner: Vec<String> = params
        .iter()
        .map(|(name, value)| format!("{name}={}", value.to_js_string()))
        .collect();
    format!("{key}{{{}}}", inner.join(","))
}

/// The page, as far as the list can see it. The file is named by its tag.
#[derive(Default)]
struct Page {
    effects: Vec<Value>,
    urls: u32,
    fail_create: u32,
}

impl ListHost<String> for Page {
    fn render(&mut self, entry: &Entry<String>, loading: bool) {
        self.effects
            .push(json!(["render", entry.get().id.clone(), loading]));
    }

    fn remove_preview(&mut self, id: &str) {
        self.effects.push(json!(["removePreview", id]));
    }

    fn clear_previews(&mut self) {
        self.effects.push(json!(["clearPreviews"]));
    }

    fn counter(&mut self, count: usize) {
        self.effects.push(json!(["counter", count]));
    }

    fn visibility(&mut self, visible: bool) {
        self.effects.push(json!(["visibility", visible]));
    }

    fn create_object_url(&mut self, file: &String) -> Option<String> {
        if self.fail_create > 0 {
            self.fail_create -= 1;
            self.effects.push(json!(["createObjectURL", file, null]));
            return None;
        }
        self.urls += 1;
        let url = format!("blob:l{}", self.urls);
        self.effects.push(json!(["createObjectURL", file, url]));
        Some(url)
    }

    fn revoke_object_url(&mut self, url: &str) {
        self.effects.push(json!(["revokeObjectURL", url]));
    }

    fn report_failure(&mut self, reason: &str) {
        let params: Params = [(
            "reason".to_owned(),
            aiia_ui_core::jscompat::JsValue::String(reason.to_owned()),
        )]
        .into_iter()
        .collect();
        self.effects.push(json!([
            "status",
            say("status.imageError", Some(&params)),
            "error"
        ]));
    }
}

/// A wait that the script started, and what it gave once it ended.
struct Open {
    wait: Wait<String>,
    given: Option<Vec<Option<Item<String>>>>,
}

struct World {
    page: Page,
    composer: Composer<String>,
    /// `taskImages`, in the order of insertion.
    parked: Vec<(String, Vec<Item<String>>)>,
    files: Value,
    /// The compressions that are open, for each file, oldest first.
    compressing: HashMap<String, Vec<Entry<String>>>,
    waits: HashMap<String, Open>,
    active: Option<String>,
}

fn item_json(item: &Item<String>) -> Value {
    json!({
        "id": item.id,
        "name": item.name,
        "size": item.size,
        "originalSize": item.original_size,
        "file": item.file,
        "previewUrl": match &item.preview_url {
            Some(url) => json!(url),
            None => json!({ "$undefined": true }),
        },
        "processing": item.processing,
        "timestamp": item.timestamp,
        "lastModified": item.last_modified,
    })
}

fn waited_json(given: &[Option<Item<String>>]) -> Value {
    Value::Array(
        given
            .iter()
            .map(|item| match item {
                Some(item) => item_json(item),
                None => json!("hole"),
            })
            .collect(),
    )
}

impl World {
    fn new(files: &Value) -> Self {
        Self {
            page: Page::default(),
            composer: Composer::new(),
            parked: Vec::new(),
            files: files.clone(),
            compressing: HashMap::new(),
            waits: HashMap::new(),
            active: None,
        }
    }

    fn parked_of(&self, task: &str) -> Option<&Vec<Item<String>>> {
        self.parked
            .iter()
            .find(|(name, _)| name == task)
            .map(|(_, list)| list)
    }

    fn picked(&self, tag: &str) -> PickedFile {
        let spec = &self.files[tag];
        PickedFile {
            meta: FileMeta::new(
                &text(&spec["name"]),
                &text(&spec["type"]),
                num(&spec["size"]),
            ),
            last_modified: Some(num(&spec["lastModified"])),
        }
    }

    /// The state after a step, as the recorder wrote it.
    fn after(&self) -> Value {
        let parked: serde_json::Map<String, Value> = self
            .parked
            .iter()
            .map(|(task, list)| {
                (
                    task.clone(),
                    Value::Array(list.iter().map(item_json).collect()),
                )
            })
            .collect();
        json!({
            "composer": self.composer.items().iter().map(item_json).collect::<Vec<_>>(),
            "parked": parked,
        })
    }

    /// An answer that waits is done when its last picture is, or when the ten seconds are over.
    /// It reads the images at that moment.
    fn conclude(&mut self, name: &str) {
        let lists: Vec<&Vec<Item<String>>> = self.parked.iter().map(|(_, list)| list).collect();
        if let Some(open) = self.waits.get_mut(name) {
            open.given = Some(open.wait.settle(&self.composer, &lists));
        }
    }

    /// One step. Gives what the step returned, and what a wait that starts says about itself.
    fn play(&mut self, op: &Value) -> (Option<Value>, Option<Value>) {
        let kind = op["op"].as_str().expect("an op");
        match kind {
            "add" => {
                let tag = op["file"].as_str().expect("a file").to_owned();
                let picked = self.picked(&tag);
                let id = op["id"].as_str().unwrap_or_default().to_owned();
                match self
                    .composer
                    .begin(&picked, tag.clone(), id, num(&op["now"]), &mut self.page)
                {
                    Ok(entry) => {
                        self.page.effects.push(json!(["compress", tag]));
                        self.compressing.entry(tag).or_default().push(entry);
                        (None, None)
                    }
                    Err(refusal) => {
                        let message = refusal.text(&mut say);
                        self.page.effects.push(json!(["status", message, "error"]));
                        (Some(json!(false)), None)
                    }
                }
            }
            "finish" => {
                let tag = op["file"].as_str().expect("a file").to_owned();
                let nth = op["nth"].as_u64().unwrap_or(0) as usize;
                let entry = self
                    .compressing
                    .get_mut(&tag)
                    .expect("a compression is open")
                    .remove(nth);
                let outcome = match op["result"].as_str().expect("a result") {
                    "ok" => Ok(Processed {
                        file: format!("{tag}~"),
                        size: num(&op["size"]),
                    }),
                    "same" => Ok(Processed {
                        file: tag.clone(),
                        size: num(&self.files[&tag]["size"]),
                    }),
                    _ => Err(text(&op["message"])),
                };
                let id = entry.get().id.clone();
                let mut lists: Vec<&mut Vec<Item<String>>> =
                    self.parked.iter_mut().map(|(_, list)| list).collect();
                let kept = self
                    .composer
                    .finish(&entry, outcome, &mut lists, &mut self.page);
                let mut ended = Vec::new();
                for (name, open) in &mut self.waits {
                    if open.given.is_none() {
                        open.wait.completed(&id);
                        if open.wait.is_over() {
                            ended.push(name.clone());
                        }
                    }
                }
                for name in ended {
                    self.conclude(&name);
                }
                (Some(json!(kept)), None)
            }
            "remove" => {
                self.composer
                    .remove(op["id"].as_str().expect("an id"), &mut self.page);
                (None, None)
            }
            "clear" => {
                self.composer.clear_all(&mut self.page);
                (None, None)
            }
            "park" => {
                let task = op["task"].as_str().expect("a task").to_owned();
                let items = self.composer.items();
                match self.parked.iter_mut().find(|(name, _)| *name == task) {
                    Some((_, list)) => *list = items,
                    None => self.parked.push((task, items)),
                }
                (None, None)
            }
            "clear_composer" => {
                self.composer.replace(&[], &mut self.page);
                (None, None)
            }
            "restore" => {
                let task = op["task"].as_str().expect("a task");
                if let Some(list) = self.parked_of(task).filter(|list| !list.is_empty()) {
                    let items = list.clone();
                    self.composer.replace(&items, &mut self.page);
                }
                (None, None)
            }
            "drop_task" => {
                let task = op["task"].as_str().expect("a task");
                self.parked.retain(|(name, _)| name != task);
                (None, None)
            }
            "activate" => {
                self.active = Some(op["task"].as_str().expect("a task").to_owned());
                (None, None)
            }
            "collect" => {
                let task = op["task"].as_str().expect("a task");
                let items = if self.active.as_deref() == Some(task) {
                    self.composer.items()
                } else {
                    self.parked_of(task).cloned().unwrap_or_default()
                };
                let found: Vec<Option<Item<String>>> =
                    with_file(&items).into_iter().map(Some).collect();
                (Some(waited_json(&found)), None)
            }
            "fail_next_create" => {
                self.page.fail_create += 1;
                (None, None)
            }
            "wait_start" => {
                let name = op["name"].as_str().expect("a name").to_owned();
                let images = match op["of"].as_str() {
                    Some(_) => self.composer.entries(),
                    None => {
                        let task = op["of"]["task"].as_str().expect("a task");
                        if self.active.as_deref() == Some(task) {
                            self.composer
                                .entries()
                                .into_iter()
                                .filter(|entry| entry.get().file.is_some())
                                .collect()
                        } else {
                            with_file(&self.parked_of(task).cloned().unwrap_or_default())
                                .into_iter()
                                .map(Entry::detached)
                                .collect()
                        }
                    }
                };
                let open: Vec<String> = self
                    .compressing
                    .values()
                    .flatten()
                    .map(|entry| entry.get().id.clone())
                    .collect();
                let wait = Wait::new(images, |id| open.iter().any(|have| have == id));
                let over = wait.is_over();
                self.waits.insert(name.clone(), Open { wait, given: None });
                if over {
                    self.conclude(&name);
                }
                (None, Some(json!(!over)))
            }
            "fire_timeout" => {
                let mut names: Vec<String> = self
                    .waits
                    .iter()
                    .filter(|(_, open)| open.given.is_none())
                    .map(|(name, _)| name.clone())
                    .collect();
                names.sort();
                for name in names {
                    self.conclude(&name);
                }
                (None, None)
            }
            "wait_end" => {
                let name = op["name"].as_str().expect("a name");
                let given = self.waits.get(name).and_then(|open| open.given.as_deref());
                (
                    Some(match given {
                        Some(given) => waited_json(given),
                        None => json!("pending"),
                    }),
                    None,
                )
            }
            other => panic!("unknown op {other}"),
        }
    }
}

#[test]
fn the_list_does_what_the_page_does_in_every_recorded_script() {
    let mut replay = Replay::new();
    let mut steps = 0usize;
    for script in cases(data(), "scripts") {
        let name = text(&script["name"]);
        let mut world = World::new(&script["files"]);
        for (index, step) in script["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .enumerate()
        {
            world.page.effects.clear();
            let (ret, waiting) = world.play(&step["op"]);
            let mut got = json!({ "effects": world.page.effects, "after": world.after() });
            let mut want = json!({ "effects": step["effects"], "after": step["after"] });
            if let Some(ret) = ret {
                got["ret"] = ret;
            }
            if let Some(waiting) = waiting {
                got["waiting"] = waiting;
            }
            for key in ["ret", "waiting"] {
                if step.get(key).is_some() {
                    want[key] = step[key].clone();
                }
            }
            replay.check(
                &format!("{name}, step {index}"),
                &step["op"],
                &canon(&got),
                &canon(&want),
            );
            steps += 1;
        }
    }
    assert!(steps > 1_500, "the file holds {steps} steps");
    replay.finish("ui_images_list");
}
