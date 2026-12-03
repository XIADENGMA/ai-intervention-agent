//! Replays `contract/vectors/ui_images_drag.json.gz`, recorded from `image-upload.js` by
//! `tools/golden/js/ui_images_drag.mjs`.
//!
//! Each script is a list of steps that the real page code took in one Node context: a drag event
//! with the types and the files that it holds, a move of the clock, a frame, a change of the number
//! of pictures in the strip, or the end of an upload. The replay plays the same steps against
//! `Drag` and a stand-in page that keeps the clock, the timers and the frames as the recorder does,
//! and compares what the page was asked to do, in order, and its state after each step.

mod common;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::OnceLock;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::image_rules::{
    Drag, DragEvent, DragHost, Dropped, OVERLAY_HIDDEN, Role, TEXTAREA_DRAG_OVER, Transfer, WIRING,
    says_limit_again,
};
use common::{canon, cases, text};
use serde_json::{Value, json};

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| vectors::load("ui_images_drag").expect("load vectors"))
}

/// The limit line that the recorder's `t` makes of `status.maxImages` with the count 10.
const LIMIT: &str = "status.maxImages{count=10}";

/// A file of a drop. The serial tells two files of one name apart, as two objects are.
#[derive(Debug, Clone, PartialEq)]
struct Named {
    serial: usize,
    name: String,
}

struct Upload {
    files: Vec<Named>,
    limit: String,
}

struct Timer {
    id: u64,
    due: u64,
    order: u64,
}

/// The page of the recorder: the clock, the timers, the frame queue and the classes that the page
/// puts on the answer box and the overlay.
struct World {
    log: Vec<Value>,
    now: u64,
    next_timer: u64,
    order: u64,
    timers: Vec<Timer>,
    frames: Vec<bool>,
    overlay: BTreeSet<String>,
    textarea: BTreeSet<String>,
    uploads: VecDeque<Upload>,
    strip: usize,
    files_made: usize,
}

impl World {
    fn new() -> Self {
        World {
            log: Vec::new(),
            now: 0,
            next_timer: 1,
            order: 0,
            timers: Vec::new(),
            frames: Vec::new(),
            overlay: BTreeSet::from([OVERLAY_HIDDEN.to_owned()]),
            textarea: BTreeSet::new(),
            uploads: VecDeque::new(),
            strip: 0,
            files_made: 0,
        }
    }

    fn class(&mut self, element: &str, action: &str, name: &str) {
        self.log.push(json!(["class", element, action, name]));
        let set = if element == "overlay" {
            &mut self.overlay
        } else {
            &mut self.textarea
        };
        if action == "add" {
            set.insert(name.to_owned());
        } else {
            set.remove(name);
        }
    }

    /// What the callback of a frame does: show the overlay or hide it.
    fn paint(&mut self, show: bool) {
        if show {
            self.class("overlay", "remove", OVERLAY_HIDDEN);
            self.class("textarea", "add", TEXTAREA_DRAG_OVER);
        } else {
            self.class("overlay", "add", OVERLAY_HIDDEN);
            self.class("textarea", "remove", TEXTAREA_DRAG_OVER);
        }
    }

    fn state(&self) -> Value {
        let mut timers: Vec<&Timer> = self.timers.iter().collect();
        timers.sort_by_key(|timer| (timer.due, timer.order));
        json!({
            "now": self.now,
            "timers": timers.iter().map(|timer| json!([timer.id, timer.due])).collect::<Vec<_>>(),
            "frames": self.frames.len(),
            "overlay": self.overlay.iter().collect::<Vec<_>>(),
            "textarea": self.textarea.iter().collect::<Vec<_>>(),
            "uploads": self.uploads.len(),
        })
    }
}

impl DragHost for World {
    fn prevent_default(&mut self) {
        self.log.push(json!(["preventDefault"]));
    }

    fn stop_propagation(&mut self) {
        self.log.push(json!(["stopPropagation"]));
    }

    fn copy_effect(&mut self) {
        self.log.push(json!(["dropEffect", "copy"]));
    }

    fn request_frame(&mut self, show: bool) {
        self.frames.push(show);
        self.log.push(json!(["requestAnimationFrame"]));
    }

    fn set_timeout(&mut self, ms: u64) -> u64 {
        let id = self.next_timer;
        self.next_timer += 1;
        self.order += 1;
        self.timers.push(Timer {
            id,
            due: self.now + ms,
            order: self.order,
        });
        self.log.push(json!(["setTimeout", id, ms]));
        id
    }

    fn clear_timeout(&mut self, id: Option<u64>) {
        self.log.push(json!(["clearTimeout", id]));
        if let Some(id) = id {
            self.timers.retain(|timer| timer.id != id);
        }
    }
}

/// The `dataTransfer` of an event: none when the step names no types.
fn transfer_of(world: &mut World, op: &Value) -> Option<Transfer<Named>> {
    let types = op.get("types")?.as_array()?;
    let names: Vec<String> = op
        .get("files")
        .and_then(Value::as_array)
        .map(|files| files.iter().map(text).collect())
        .unwrap_or_default();
    let files = names
        .into_iter()
        .map(|name| {
            world.files_made += 1;
            Named {
                serial: world.files_made,
                name,
            }
        })
        .collect();
    Some(Transfer {
        types: types.iter().map(text).collect(),
        files,
    })
}

fn handler_name(event: DragEvent) -> &'static str {
    match event {
        DragEvent::Enter => "dragEnterHandler",
        DragEvent::Over => "dragOverHandler",
        DragEvent::Leave => "dragLeaveHandler",
        DragEvent::Drop => "dropHandler",
    }
}

/// The calls that the start of the page makes on the document, in order.
fn listen_log() -> Vec<Value> {
    WIRING
        .iter()
        .map(|listen| {
            let name = match listen.role {
                Role::PreventDefaults => "preventDefaults",
                Role::Handler => handler_name(listen.event),
            };
            let passive = if listen.not_passive() {
                "passive:false"
            } else {
                "default"
            };
            json!(["listen", listen.event.name(), name, passive])
        })
        .collect()
}

fn event_of(name: &str) -> DragEvent {
    match name {
        "dragenter" => DragEvent::Enter,
        "dragover" => DragEvent::Over,
        "dragleave" => DragEvent::Leave,
        "drop" => DragEvent::Drop,
        other => panic!("unknown event {other}"),
    }
}

/// The listeners of the document run in the order that they were added.
fn dispatch(world: &mut World, drag: &mut Drag, event: DragEvent, op: &Value) {
    let transfer = transfer_of(world, op);
    for listen in WIRING.iter().filter(|listen| listen.event == event) {
        match listen.role {
            Role::PreventDefaults => Drag::prevent_defaults(transfer.as_ref(), world),
            Role::Handler => match event {
                DragEvent::Enter => drag.enter(transfer.as_ref(), world),
                DragEvent::Over => drag.over(transfer.as_ref(), world),
                DragEvent::Leave => drag.leave(transfer.as_ref(), world),
                DragEvent::Drop => {
                    let strip = world.strip;
                    match drag.drop(transfer.as_ref(), strip, || LIMIT.to_owned(), world) {
                        Dropped::Nothing => {}
                        Dropped::Full(message) => {
                            world.log.push(json!(["status", message, "error"]));
                        }
                        Dropped::Upload { files, limit } => {
                            let names: Vec<&str> =
                                files.iter().map(|file| file.name.as_str()).collect();
                            world.log.push(json!(["upload", names]));
                            world.uploads.push_back(Upload { files, limit });
                        }
                    }
                }
            },
        }
    }
}

fn advance(world: &mut World, drag: &mut Drag, ms: u64) {
    let target = world.now + ms;
    loop {
        let next = world
            .timers
            .iter()
            .filter(|timer| timer.due <= target)
            .min_by_key(|timer| (timer.due, timer.order))
            .map(|timer| (timer.id, timer.due));
        let Some((id, due)) = next else { break };
        world.timers.retain(|timer| timer.id != id);
        world.now = world.now.max(due);
        world.log.push(json!(["timer", id]));
        drag.timer_fired(id, world);
    }
    world.now = target;
}

fn upload_done(world: &mut World, op: &Value) {
    let Some(upload) = world.uploads.pop_front() else {
        return;
    };
    let reasons: BTreeMap<usize, String> = upload
        .files
        .iter()
        .enumerate()
        .filter_map(|(index, file)| {
            let reason = op.get("reasons")?.as_array()?.get(index)?.as_str()?;
            Some((file.serial, reason.to_owned()))
        })
        .collect();
    if says_limit_again(&upload.files, &upload.limit, |file| {
        reasons.get(&file.serial).cloned()
    }) {
        world.log.push(json!(["status", upload.limit, "error"]));
    }
}

fn play(world: &mut World, drag: &mut Drag, op: &Value) {
    let kind = op["op"].as_str().expect("an op");
    match kind {
        "dragenter" | "dragover" | "dragleave" | "drop" => {
            dispatch(world, drag, event_of(kind), op);
        }
        "advance" => advance(world, drag, op["ms"].as_u64().expect("milliseconds")),
        "frame" => {
            let batch = std::mem::take(&mut world.frames);
            world.log.push(json!(["frame", batch.len()]));
            for show in batch {
                world.paint(show);
            }
        }
        "strip" => {
            world.strip = usize::try_from(op["count"].as_u64().expect("a count")).expect("a count")
        }
        "upload_done" => upload_done(world, op),
        other => panic!("unknown op {other}"),
    }
}

#[test]
fn the_drop_does_what_the_page_does_in_every_recorded_script() {
    let mut replay = Replay::new();
    let mut steps = 0usize;
    for script in cases(data(), "scripts") {
        let name = text(&script["name"]);
        let mut world = World::new();
        let mut drag = Drag::new();
        replay.check(
            &format!("{name}, start"),
            &json!(null),
            &canon(&json!({ "log": listen_log(), "started": true, "state": world.state() })),
            &canon(&script["start"]),
        );
        for (index, step) in script["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .enumerate()
        {
            world.log.clear();
            play(&mut world, &mut drag, &step["op"]);
            let got = json!({ "effects": world.log, "after": world.state() });
            let want = json!({ "effects": step["effects"], "after": step["after"] });
            replay.check(
                &format!("{name}, step {index}"),
                &step["op"],
                &canon(&got),
                &canon(&want),
            );
            steps += 1;
        }
    }
    assert!(steps > 2_000, "the file holds {steps} steps");
    replay.finish("ui_images_drag");
}
