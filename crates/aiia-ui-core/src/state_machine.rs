//! The three state machines of the page: `connection`, `content` and `interaction`
//! (`static/js/state.js`, `AIIAState.createMachine`).
//!
//! A machine holds one status, a table of the moves that each status allows, and a list of
//! listeners. States are text, as in the script, so a move to a word that no table knows is
//! refused with the message of the old page.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// A listener. It gets the previous status and the new one.
pub type Callback = Rc<dyn Fn(&str, &str)>;

/// `ConnectionStatus`.
pub mod connection_status {
    pub const IDLE: &str = "idle";
    pub const CONNECTING: &str = "connecting";
    pub const CONNECTED: &str = "connected";
    pub const DISCONNECTED: &str = "disconnected";
    pub const RETRYING: &str = "retrying";
    pub const CLOSED: &str = "closed";
}

/// `ContentStatus`.
pub mod content_status {
    pub const SKELETON: &str = "skeleton";
    pub const LOADING: &str = "loading";
    pub const READY: &str = "ready";
    pub const EMPTY: &str = "empty";
    pub const ERROR: &str = "error";
}

/// `InteractionPhase`.
pub mod interaction_phase {
    pub const VIEWING: &str = "viewing";
    pub const COMPOSING: &str = "composing";
    pub const SUBMITTING: &str = "submitting";
    pub const COOLDOWN: &str = "cooldown";
}

type Table = &'static [(&'static str, &'static [&'static str])];

const CONNECTION: Table = &[
    ("idle", &["connecting", "closed"]),
    ("connecting", &["connected", "disconnected", "closed"]),
    ("connected", &["disconnected", "closed"]),
    ("disconnected", &["retrying", "closed"]),
    ("retrying", &["connecting", "closed"]),
    ("closed", &["idle"]),
];

const CONTENT: Table = &[
    ("skeleton", &["loading", "ready"]),
    ("loading", &["ready", "empty", "error"]),
    ("ready", &["loading", "empty", "error"]),
    ("empty", &["loading", "ready"]),
    ("error", &["loading", "skeleton"]),
];

const INTERACTION: Table = &[
    ("viewing", &["composing"]),
    ("composing", &["viewing", "submitting"]),
    ("submitting", &["cooldown", "composing"]),
    ("cooldown", &["viewing", "composing"]),
];

/// Which machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Connection,
    Content,
    Interaction,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Connection, Kind::Content, Kind::Interaction];

    /// The name that `createMachine` takes. Any other name has no machine.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Connection => "connection",
            Self::Content => "content",
            Self::Interaction => "interaction",
        }
    }

    /// `TRANSITIONS[kind]`: each status and the statuses that it may move to, in the order of the
    /// old table.
    pub fn transitions(self) -> Table {
        match self {
            Self::Connection => CONNECTION,
            Self::Content => CONTENT,
            Self::Interaction => INTERACTION,
        }
    }

    /// Whether `status` is a key of the table. A word like `toString` is not, though every
    /// object has that property.
    pub fn has_status(self, status: &str) -> bool {
        self.transitions().iter().any(|(name, _)| *name == status)
    }

    /// The statuses that `from` may move to. A status that is not in the table moves nowhere.
    pub fn allowed(self, from: &str) -> &'static [&'static str] {
        self.transitions()
            .iter()
            .find(|(name, _)| *name == from)
            .map_or(&[], |(_, allowed)| *allowed)
    }
}

/// What a machine refuses. The text is the message of the old script.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("AIIAState: unknown state machine {0}")]
    UnknownMachine(String),
    #[error("AIIAState: {kind} initial state {state} is invalid")]
    InvalidInitial { kind: &'static str, state: String },
    #[error("AIIAState: {kind} reset target {target} is invalid")]
    InvalidReset { kind: &'static str, target: String },
    #[error("{kind}: {from} -> {to} is not allowed; allowed: {allowed}")]
    InvalidTransition {
        kind: &'static str,
        from: String,
        to: String,
        /// A JSON array, as `JSON.stringify` writes it.
        allowed: String,
    },
}

impl Error {
    /// The `name` of the error object that the old script threw.
    pub fn name(&self) -> &'static str {
        match self {
            Self::InvalidTransition { .. } => "InvalidTransition",
            _ => "Error",
        }
    }
}

/// One machine: `createMachine(kind, initial)`.
pub struct Machine {
    kind: Kind,
    status: RefCell<String>,
    listeners: RefCell<Vec<Callback>>,
}

impl Machine {
    /// `createMachine(kind, initial)` with a kind that is known.
    pub fn new(kind: Kind, initial: &str) -> Result<Rc<Self>, Error> {
        if !kind.has_status(initial) {
            return Err(Error::InvalidInitial {
                kind: kind.name(),
                state: initial.to_owned(),
            });
        }
        Ok(Rc::new(Self {
            kind,
            status: RefCell::new(initial.to_owned()),
            listeners: RefCell::new(Vec::new()),
        }))
    }

    /// `createMachine(kind, initial)` with the name of the kind.
    pub fn create(kind: &str, initial: &str) -> Result<Rc<Self>, Error> {
        let kind = Kind::parse(kind).ok_or_else(|| Error::UnknownMachine(kind.to_owned()))?;
        Self::new(kind, initial)
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// `status`.
    pub fn status(&self) -> String {
        self.status.borrow().clone()
    }

    /// `is(target)`.
    pub fn is(&self, target: &str) -> bool {
        *self.status.borrow() == target
    }

    /// `canTransition(target)`: the current status is always allowed.
    pub fn can_transition(&self, target: &str) -> bool {
        let status = self.status.borrow();
        target == *status || self.kind.allowed(&status).contains(&target)
    }

    /// `transition(target)`. The same status is not a move and calls no listener.
    ///
    /// The listeners are read from the list one at a time, as the old loop reads its array. A
    /// listener that unsubscribes itself makes the one after it miss this call, and one that
    /// subscribes another is followed by it in the same call. Each listener gets the status as it
    /// stands when its turn comes.
    pub fn transition(&self, target: &str) -> Result<(), Error> {
        if self.is(target) {
            return Ok(());
        }
        if !self.can_transition(target) {
            let from = self.status();
            let allowed = self.kind.allowed(&from);
            return Err(Error::InvalidTransition {
                kind: self.kind.name(),
                from,
                to: target.to_owned(),
                allowed: json_list(allowed),
            });
        }
        let previous = std::mem::replace(&mut *self.status.borrow_mut(), target.to_owned());
        let mut index = 0;
        loop {
            let Some(listener) = self.listeners.borrow().get(index).cloned() else {
                break;
            };
            let now = self.status();
            listener(&previous, &now);
            index += 1;
        }
        Ok(())
    }

    /// `onChange(cb)`.
    pub fn on_change(self: &Rc<Self>, callback: Callback) -> Unsubscribe {
        self.listeners.borrow_mut().push(callback.clone());
        Unsubscribe {
            machine: Rc::downgrade(self),
            callback,
        }
    }

    /// `reset(to)`: set the status without calling a listener.
    pub fn reset(&self, to: &str) -> Result<(), Error> {
        if !self.kind.has_status(to) {
            return Err(Error::InvalidReset {
                kind: self.kind.name(),
                target: to.to_owned(),
            });
        }
        *self.status.borrow_mut() = to.to_owned();
        Ok(())
    }
}

/// The function that `onChange` gives back. It removes the first subscription of its callback,
/// which is not always the one it came from when the same callback was added twice. Calling it
/// again removes the next one, and calling it when none is left does nothing.
pub struct Unsubscribe {
    machine: Weak<Machine>,
    callback: Callback,
}

impl Unsubscribe {
    pub fn call(&self) {
        let Some(machine) = self.machine.upgrade() else {
            return;
        };
        let mut listeners = machine.listeners.borrow_mut();
        if let Some(index) = listeners
            .iter()
            .position(|listener| Rc::ptr_eq(listener, &self.callback))
        {
            listeners.remove(index);
        }
    }
}

fn json_list(items: &[&str]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| format!("\"{item}\"")).collect();
    format!("[{}]", quoted.join(","))
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    fn recorder() -> (Callback, Rc<RefCell<Vec<String>>>) {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let sink = calls.clone();
        let callback: Callback = Rc::new(move |previous, next| {
            sink.borrow_mut().push(format!("{previous}>{next}"));
        });
        (callback, calls)
    }

    #[test]
    fn a_move_the_table_allows_changes_the_status_and_tells_the_listeners() {
        let machine = Machine::new(Kind::Content, "ready").unwrap();
        let (callback, calls) = recorder();
        machine.on_change(callback);
        machine.transition("loading").unwrap();
        machine.transition("loading").unwrap();
        machine.transition("error").unwrap();
        assert_eq!(machine.status(), "error");
        assert_eq!(*calls.borrow(), ["ready>loading", "loading>error"]);
    }

    #[test]
    fn a_move_the_table_refuses_names_the_moves_that_are_allowed() {
        let machine = Machine::new(Kind::Connection, "idle").unwrap();
        let error = machine.transition("connected").unwrap_err();
        assert_eq!(error.name(), "InvalidTransition");
        assert_eq!(
            error.to_string(),
            r#"connection: idle -> connected is not allowed; allowed: ["connecting","closed"]"#
        );
        assert_eq!(machine.status(), "idle");
    }

    #[test]
    fn a_machine_needs_a_kind_and_a_status_that_the_table_has() {
        assert_eq!(
            Machine::create("nope", "idle").err().unwrap().to_string(),
            "AIIAState: unknown state machine nope"
        );
        assert_eq!(
            Machine::create("content", "toString")
                .err()
                .unwrap()
                .to_string(),
            "AIIAState: content initial state toString is invalid"
        );
        let machine = Machine::create("interaction", "viewing").unwrap();
        assert_eq!(
            machine.reset("idle").unwrap_err().to_string(),
            "AIIAState: interaction reset target idle is invalid"
        );
    }

    #[test]
    fn reset_sets_the_status_without_calling_a_listener() {
        let machine = Machine::new(Kind::Content, "ready").unwrap();
        let (callback, calls) = recorder();
        machine.on_change(callback);
        machine.reset("skeleton").unwrap();
        assert_eq!(machine.status(), "skeleton");
        assert!(calls.borrow().is_empty());
    }

    #[test]
    fn a_listener_that_leaves_makes_the_next_one_miss_the_call() {
        let machine = Machine::new(Kind::Content, "skeleton").unwrap();
        let later = Rc::new(Cell::new(0));
        let handle: Rc<RefCell<Option<Unsubscribe>>> = Rc::new(RefCell::new(None));
        let own = handle.clone();
        let first: Callback = Rc::new(move |_, _| {
            if let Some(unsubscribe) = own.borrow().as_ref() {
                unsubscribe.call();
            }
        });
        let count = later.clone();
        let second: Callback = Rc::new(move |_, _| count.set(count.get() + 1));
        *handle.borrow_mut() = Some(machine.on_change(first));
        machine.on_change(second);
        machine.transition("loading").unwrap();
        assert_eq!(later.get(), 0);
        machine.transition("ready").unwrap();
        assert_eq!(later.get(), 1);
    }

    #[test]
    fn the_same_callback_added_twice_leaves_the_first_slot_first() {
        let machine = Machine::new(Kind::Content, "ready").unwrap();
        let (callback, calls) = recorder();
        let first = machine.on_change(callback.clone());
        let second = machine.on_change(callback);
        second.call();
        machine.transition("loading").unwrap();
        assert_eq!(calls.borrow().len(), 1);
        first.call();
        first.call();
        machine.transition("ready").unwrap();
        assert_eq!(calls.borrow().len(), 1);
    }

    #[test]
    fn every_table_names_only_its_own_statuses() {
        for kind in Kind::ALL {
            for (from, moves) in kind.transitions() {
                assert!(kind.has_status(from));
                for target in *moves {
                    assert!(kind.has_status(target), "{kind:?} {from} -> {target}");
                    assert_ne!(from, target);
                }
            }
        }
    }
}
