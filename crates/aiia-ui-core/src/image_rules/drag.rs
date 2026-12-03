//! The drop of files on the page: port of `initializeDragAndDrop` in `image-upload.js`.
//!
//! The overlay shows while files are dragged over the page and hides a moment after they leave.
//! Three throttles keep the stream of `dragenter`, `dragover` and `dragleave` events down, and a
//! counter tells the last leave from the leave of a child element. A drop hides the overlay at once,
//! and hands the files to the upload when the strip has room.
//!
//! The module owns the counter, the hide timer and the three throttles. The page owns the document,
//! the clock and the frames. It asks for them through [`DragHost`], and it calls
//! [`Drag::timer_fired`] when a timer that [`DragHost::set_timeout`] made runs. A frame that was
//! asked for needs no call back: the page shows or hides the overlay when it comes
//! ([`OVERLAY_HIDDEN`], [`TEXTAREA_DRAG_OVER`]).

use super::MAX_IMAGE_COUNT;

/// The class that hides the overlay.
pub const OVERLAY_HIDDEN: &str = "hidden";

/// The class that the answer box carries while files are over the page.
pub const TEXTAREA_DRAG_OVER: &str = "textarea-drag-over";

/// The throttle of `dragenter`.
pub const ENTER_THROTTLE_MS: u64 = 100;

/// The throttle of `dragleave`.
pub const LEAVE_THROTTLE_MS: u64 = 50;

/// The throttle of `dragover`.
pub const OVER_THROTTLE_MS: u64 = 50;

/// The pause between the last leave and the hiding of the overlay.
pub const HIDE_DELAY_MS: u64 = 100;

/// The four events of a drag that the page listens to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragEvent {
    Enter,
    Over,
    Leave,
    Drop,
}

impl DragEvent {
    /// The name of the event.
    pub fn name(self) -> &'static str {
        match self {
            DragEvent::Enter => "dragenter",
            DragEvent::Over => "dragover",
            DragEvent::Leave => "dragleave",
            DragEvent::Drop => "drop",
        }
    }
}

/// What a listener of the page does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// [`Drag::prevent_defaults`]: keeps the browser from opening the file.
    PreventDefaults,
    /// The handler of the event: [`Drag::enter`], [`Drag::over`], [`Drag::leave`] or
    /// [`Drag::drop`].
    Handler,
}

/// One listener that the page adds to the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listen {
    pub event: DragEvent,
    pub role: Role,
}

impl Listen {
    /// The old code adds the listeners of [`Role::PreventDefaults`] with `{ passive: false }`.
    pub fn not_passive(self) -> bool {
        self.role == Role::PreventDefaults
    }
}

/// The listeners, in the order in which the old code adds them. The first four ask the browser for
/// a listener that is not passive, because they call `preventDefault`. The order counts: on the
/// same node the listeners run in the order they were added.
pub const WIRING: [Listen; 8] = [
    Listen {
        event: DragEvent::Enter,
        role: Role::PreventDefaults,
    },
    Listen {
        event: DragEvent::Over,
        role: Role::PreventDefaults,
    },
    Listen {
        event: DragEvent::Leave,
        role: Role::PreventDefaults,
    },
    Listen {
        event: DragEvent::Drop,
        role: Role::PreventDefaults,
    },
    Listen {
        event: DragEvent::Enter,
        role: Role::Handler,
    },
    Listen {
        event: DragEvent::Leave,
        role: Role::Handler,
    },
    Listen {
        event: DragEvent::Over,
        role: Role::Handler,
    },
    Listen {
        event: DragEvent::Drop,
        role: Role::Handler,
    },
];

/// `event.dataTransfer`: the types of the drag and the files that it holds. An event that has no
/// `dataTransfer` is `None` where a [`Transfer`] is taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer<F> {
    pub types: Vec<String>,
    pub files: Vec<F>,
}

impl<F> Transfer<F> {
    /// `dataTransferHasFiles` for an event that has a transfer: the types hold `Files`.
    pub fn has_files(&self) -> bool {
        self.types.iter().any(|kind| kind == "Files")
    }
}

fn carries_files<F>(transfer: Option<&Transfer<F>>) -> bool {
    transfer.is_some_and(Transfer::has_files)
}

/// What the drag asks of the page.
pub trait DragHost {
    fn prevent_default(&mut self);
    fn stop_propagation(&mut self);
    /// `event.dataTransfer.dropEffect = "copy"`.
    fn copy_effect(&mut self);
    /// `rafUpdate(...)` that shows the overlay (`true`) or hides it (`false`).
    fn request_frame(&mut self, show: bool);
    /// `setTimeout(callback, ms)`. The id is the one that the page gives back to
    /// [`Drag::timer_fired`] and that [`DragHost::clear_timeout`] takes.
    fn set_timeout(&mut self, ms: u64) -> u64;
    /// `clearTimeout(id)`. `None` is `clearTimeout(null)`, which the old code calls for a timer that
    /// was never made.
    fn clear_timeout(&mut self, id: Option<u64>);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gate {
    Enter,
    Leave,
    Over,
}

impl Gate {
    fn index(self) -> usize {
        match self {
            Gate::Enter => 0,
            Gate::Leave => 1,
            Gate::Over => 2,
        }
    }
}

/// What a timer does when it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Timer {
    /// The pause of a throttle ends.
    Gate(Gate),
    /// The last leave was long enough ago: the overlay goes.
    Hide,
}

/// What a drop leaves for the page to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dropped<F> {
    /// The event holds no files.
    Nothing,
    /// The strip is full. The page says the limit message as an error and uploads nothing.
    Full(String),
    /// Upload `files`, then ask [`says_limit_again`] with `limit`.
    Upload { files: Vec<F>, limit: String },
}

/// The state of the drag: `dragCounter`, `dragTimer` and the three `inThrottle` flags.
#[derive(Debug, Default)]
pub struct Drag {
    counter: i64,
    hide_timer: Option<u64>,
    paused: [bool; 3],
    waiting: Vec<(u64, Timer)>,
}

impl Drag {
    pub fn new() -> Self {
        Self::default()
    }

    /// `preventDefaults`: an event that carries files is not for the browser, and not for the
    /// elements above the document either.
    pub fn prevent_defaults<F>(transfer: Option<&Transfer<F>>, host: &mut dyn DragHost) {
        if !carries_files(transfer) {
            return;
        }
        host.prevent_default();
        host.stop_propagation();
    }

    /// The handler of `dragenter`.
    pub fn enter<F>(&mut self, transfer: Option<&Transfer<F>>, host: &mut dyn DragHost) {
        if !carries_files(transfer) {
            return;
        }
        if self.is_paused(Gate::Enter) {
            return;
        }
        self.counter += 1;
        host.request_frame(true);
        self.close(Gate::Enter, ENTER_THROTTLE_MS, host);
    }

    /// The handler of `dragleave`. The overlay goes when the counter is back at zero, and only
    /// after a pause, so that the next `dragenter` of a child element can keep it.
    pub fn leave<F>(&mut self, transfer: Option<&Transfer<F>>, host: &mut dyn DragHost) {
        if !carries_files(transfer) {
            return;
        }
        if self.is_paused(Gate::Leave) {
            return;
        }
        self.counter -= 1;
        if self.counter <= 0 {
            self.counter = 0;
            self.clear_hide_timer(host);
            self.hide_timer = Some(self.start(Timer::Hide, HIDE_DELAY_MS, host));
        }
        self.close(Gate::Leave, LEAVE_THROTTLE_MS, host);
    }

    /// The handler of `dragover`.
    pub fn over<F>(&mut self, transfer: Option<&Transfer<F>>, host: &mut dyn DragHost) {
        if !carries_files(transfer) {
            return;
        }
        if self.is_paused(Gate::Over) {
            return;
        }
        host.copy_effect();
        self.close(Gate::Over, OVER_THROTTLE_MS, host);
    }

    /// The handler of `drop`. It runs for any drop, with files or without: the check on the types
    /// belongs to the other handlers. `strip_len` is the number of pictures in the strip.
    /// `limit_message` is the translated `status.maxImages`.
    ///
    /// The old code reads the files at once, because the browser empties the list when the event
    /// is over. The caller does the same and hands them over in `transfer`.
    pub fn drop<F: Clone>(
        &mut self,
        transfer: Option<&Transfer<F>>,
        strip_len: usize,
        limit_message: impl FnOnce() -> String,
        host: &mut dyn DragHost,
    ) -> Dropped<F> {
        self.counter = 0;
        self.clear_hide_timer(host);
        host.request_frame(false);
        let files = transfer
            .map(|transfer| transfer.files.as_slice())
            .filter(|files| !files.is_empty());
        let Some(files) = files else {
            return Dropped::Nothing;
        };
        let limit = limit_message();
        if strip_len >= MAX_IMAGE_COUNT {
            return Dropped::Full(limit);
        }
        Dropped::Upload {
            files: files.to_vec(),
            limit,
        }
    }

    /// A timer that [`DragHost::set_timeout`] made has run. A timer that was cleared never calls
    /// this, and an id that is not known is ignored.
    pub fn timer_fired(&mut self, id: u64, host: &mut dyn DragHost) {
        let Some(at) = self.waiting.iter().position(|(have, _)| *have == id) else {
            return;
        };
        let (_, timer) = self.waiting.remove(at);
        match timer {
            Timer::Gate(gate) => self.paused[gate.index()] = false,
            Timer::Hide => host.request_frame(false),
        }
    }

    /// `cleanupDragAndDrop` without the overlay: the hide timer is cleared and the counter reset.
    /// The page hides the overlay itself, at once and not on a frame, and takes its listeners off.
    pub fn cleanup(&mut self, host: &mut dyn DragHost) {
        self.clear_hide_timer(host);
        self.counter = 0;
    }

    /// The start of `throttle`: a call during the pause is lost.
    fn is_paused(&self, gate: Gate) -> bool {
        self.paused[gate.index()]
    }

    /// The end of `throttle`: the pause starts after the call has run.
    fn close(&mut self, gate: Gate, limit: u64, host: &mut dyn DragHost) {
        self.paused[gate.index()] = true;
        self.start(Timer::Gate(gate), limit, host);
    }

    fn start(&mut self, timer: Timer, ms: u64, host: &mut dyn DragHost) -> u64 {
        let id = host.set_timeout(ms);
        self.waiting.push((id, timer));
        id
    }

    /// `clearTimeout(dragTimer)`. The old code keeps the id of a timer that has run, and clears it
    /// again, so the call is made with that id.
    fn clear_hide_timer(&mut self, host: &mut dyn DragHost) {
        host.clear_timeout(self.hide_timer);
        if let Some(id) = self.hide_timer {
            self.waiting.retain(|(have, _)| *have != id);
        }
    }
}

/// What the drop says when its upload is over: whether the limit line is said once more. It is
/// when a file was refused for the limit, which `reason_of` tells by the reason that the upload
/// kept for the file. A file refused for another reason, a PDF for example, does not make the limit
/// the thing to say.
pub fn says_limit_again<F>(
    files: &[F],
    limit: &str,
    reason_of: impl Fn(&F) -> Option<String>,
) -> bool {
    files
        .iter()
        .any(|file| reason_of(file).as_deref() == Some(limit))
}
