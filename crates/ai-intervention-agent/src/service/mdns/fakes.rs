//! Test doubles for the seams of this module.
//!
//! The tests of this module use them, and so can the tests of the code that starts the service.
//! Each one records what it was asked, or answers from a script that the test changes while it
//! runs.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::lifecycle::{Console, MdnsSettings, SettingsError, SettingsSource};
use super::network::{Card, NetworkProbe, ProbeError};
use super::publisher::{CloseError, OpenError, Publisher, RegisterError, Responder};
use super::record::ServiceRecord;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A network that a test sets up and changes. It counts how often it is read.
#[derive(Debug, Default)]
pub struct ScriptedNetwork {
    cards: Mutex<Vec<Card>>,
    route: Mutex<Option<String>>,
    /// The card list cannot be read from this read on (counting from 1), like a system whose
    /// list stops working.
    fail_from: Mutex<Option<usize>>,
    reads: AtomicUsize,
    calls: Mutex<Vec<&'static str>>,
}

impl ScriptedNetwork {
    pub fn new(cards: Vec<Card>, route: Option<String>) -> Self {
        Self {
            cards: Mutex::new(cards),
            route: Mutex::new(route),
            ..Self::default()
        }
    }

    pub fn set_cards(&self, cards: Vec<Card>) {
        *locked(&self.cards) = cards;
    }

    pub fn set_route(&self, route: Option<String>) {
        *locked(&self.route) = route;
    }

    pub fn fail_cards_from(&self, read: Option<usize>) {
        *locked(&self.fail_from) = read;
    }

    /// The reads so far, `"cards"` for a card list and `"route"` for a route lookup.
    pub fn calls(&self) -> Vec<&'static str> {
        locked(&self.calls).clone()
    }

    /// Forget the reads, so that `fail_cards_from` counts from the next one.
    pub fn reset_calls(&self) {
        locked(&self.calls).clear();
        self.reads.store(0, Ordering::SeqCst);
    }
}

impl NetworkProbe for ScriptedNetwork {
    fn cards(&self) -> Result<Vec<Card>, ProbeError> {
        locked(&self.calls).push("cards");
        let read = self.reads.fetch_add(1, Ordering::SeqCst) + 1;
        if locked(&self.fail_from).is_some_and(|from| read >= from) {
            return Err(ProbeError("the interface list cannot be read".to_owned()));
        }
        Ok(locked(&self.cards).clone())
    }

    fn route_source(&self) -> Option<String> {
        locked(&self.calls).push("route");
        locked(&self.route).clone()
    }
}

/// What a fake responder was asked.
#[derive(Debug, Clone, PartialEq)]
pub enum PublisherEvent {
    Open,
    Register(ServiceRecord),
    Unregister(ServiceRecord),
    Close,
}

/// How one fake responder behaves, from `open` to `close`.
#[derive(Debug, Clone, Default)]
pub struct ResponderScript {
    /// `open` fails with this text.
    pub open_error: Option<String>,
    pub register: RegisterScript,
    pub unregister_error: Option<String>,
    pub close_error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub enum RegisterScript {
    #[default]
    Succeeds,
    NameTaken,
    Fails(String),
}

/// A publisher that records every call. Each `open` takes the next script of the queue, and
/// a responder that finds the queue empty does everything right.
#[derive(Debug, Default)]
pub struct FakePublisher {
    events: Arc<Mutex<Vec<PublisherEvent>>>,
    scripts: Mutex<VecDeque<ResponderScript>>,
}

impl FakePublisher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue the behavior of a responder that has not been opened yet.
    pub fn script(&self, script: ResponderScript) {
        locked(&self.scripts).push_back(script);
    }

    pub fn events(&self) -> Vec<PublisherEvent> {
        locked(&self.events).clone()
    }

    /// Return the events and forget them.
    pub fn take_events(&self) -> Vec<PublisherEvent> {
        std::mem::take(&mut *locked(&self.events))
    }
}

impl Publisher for FakePublisher {
    fn open(&self) -> Result<Box<dyn Responder>, OpenError> {
        locked(&self.events).push(PublisherEvent::Open);
        let script = locked(&self.scripts).pop_front().unwrap_or_default();
        if let Some(text) = script.open_error {
            return Err(OpenError(text));
        }
        Ok(Box::new(FakeResponder {
            events: Arc::clone(&self.events),
            register: script.register,
            unregister_error: script.unregister_error,
            close_error: script.close_error,
        }))
    }
}

struct FakeResponder {
    events: Arc<Mutex<Vec<PublisherEvent>>>,
    register: RegisterScript,
    unregister_error: Option<String>,
    close_error: Option<String>,
}

impl Responder for FakeResponder {
    fn register(&mut self, record: &ServiceRecord) -> Result<(), RegisterError> {
        locked(&self.events).push(PublisherEvent::Register(record.clone()));
        match &self.register {
            RegisterScript::Succeeds => Ok(()),
            RegisterScript::NameTaken => Err(RegisterError::NameTaken),
            RegisterScript::Fails(text) => Err(RegisterError::Failed(text.clone())),
        }
    }

    fn unregister(&mut self, record: &ServiceRecord) -> Result<(), CloseError> {
        locked(&self.events).push(PublisherEvent::Unregister(record.clone()));
        match &self.unregister_error {
            None => Ok(()),
            Some(text) => Err(CloseError::new("OSError", text.clone())),
        }
    }

    fn close(&mut self) -> Result<(), CloseError> {
        locked(&self.events).push(PublisherEvent::Close);
        match &self.close_error {
            None => Ok(()),
            Some(text) => Err(CloseError::new("OSError", text.clone())),
        }
    }
}

/// A console that keeps the lines.
#[derive(Debug, Default)]
pub struct RecordingConsole {
    lines: Mutex<Vec<String>>,
}

impl RecordingConsole {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn lines(&self) -> Vec<String> {
        locked(&self.lines).clone()
    }

    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *locked(&self.lines))
    }
}

impl Console for RecordingConsole {
    fn print_line(&self, line: &str) {
        locked(&self.lines).push(line.to_owned());
    }
}

/// Settings that a test sets and changes.
#[derive(Debug)]
pub struct FakeSettings {
    settings: Mutex<MdnsSettings>,
    failure: Mutex<Option<String>>,
    config_file: Mutex<Option<String>>,
}

impl FakeSettings {
    pub fn new(settings: MdnsSettings) -> Self {
        Self {
            settings: Mutex::new(settings),
            failure: Mutex::new(None),
            config_file: Mutex::new(None),
        }
    }

    pub fn set(&self, settings: MdnsSettings) {
        *locked(&self.settings) = settings;
    }

    /// Make the read fail with this text, or work again with `None`. The settings that were set
    /// last come back.
    pub fn fail_with(&self, text: Option<String>) {
        *locked(&self.failure) = text;
    }

    pub fn set_config_file(&self, path: Option<String>) {
        *locked(&self.config_file) = path;
    }
}

impl SettingsSource for FakeSettings {
    fn mdns_settings(&self) -> Result<MdnsSettings, SettingsError> {
        match locked(&self.failure).clone() {
            Some(text) => Err(SettingsError(text)),
            None => Ok(locked(&self.settings).clone()),
        }
    }

    fn config_file(&self) -> Option<String> {
        locked(&self.config_file).clone()
    }
}
