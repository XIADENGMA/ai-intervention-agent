//! Requests from the server to the client, and the answers that come back.
//!
//! The server asks the client one thing, `roots/list`. The request leaves with an identifier
//! that the server counts up from 1, as the Python SDK does, and the answer finds the waiting
//! call by that identifier. A string that spells an integer finds it too: the SDK reads the
//! identifier of an answer as an integer when it can. An answer with an identifier that nobody
//! waits for is dropped, whether it is late or never was asked for.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Mutex, PoisonError};

use serde_json::Value;
use tokio::sync::oneshot;

use crate::config::pyint::parse_int;

/// What came back for a request.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// The `result` of a success response.
    Result(Value),
    /// An error response. Its code and text do not matter to the caller.
    Error,
    /// The input ended before the answer came.
    Closed,
}

/// The state of the requests that the server sent on one connection.
#[derive(Debug, Default)]
pub struct BackChannel {
    /// Whether the client said in `initialize` that it has roots.
    roots: AtomicBool,
    last_id: AtomicI64,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    closed: bool,
    waiting: HashMap<i64, oneshot::Sender<Answer>>,
}

/// The key of a waiting request for the identifier in an answer: an integer, or a string that
/// Python's `int()` reads as one.
fn key_of(id: &Value) -> Option<i64> {
    match id {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => parse_int(text).and_then(|value| i64::try_from(value).ok()),
        _ => None,
    }
}

impl BackChannel {
    /// Record whether the client declared the `roots` capability. Each `initialize` that passes
    /// its checks replaces the earlier answer.
    pub fn declare_roots(&self, declared: bool) {
        self.roots.store(declared, Ordering::Release);
    }

    pub fn roots_declared(&self) -> bool {
        self.roots.load(Ordering::Acquire)
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reserve an identifier for a request that is about to leave. The receiver gets the answer.
    /// After the connection closed it gets [`Answer::Closed`] at once.
    pub fn register(&self) -> (i64, oneshot::Receiver<Answer>) {
        let id = self.last_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (sender, receiver) = oneshot::channel();
        let mut state = self.state();
        if state.closed {
            let _ = sender.send(Answer::Closed);
        } else {
            state.waiting.insert(id, sender);
        }
        (id, receiver)
    }

    /// Hand an answer to the call that waits for it, if any.
    pub fn resolve(&self, id: &Value, answer: Answer) {
        let Some(key) = key_of(id) else {
            return;
        };
        let sender = self.state().waiting.remove(&key);
        if let Some(sender) = sender {
            let _ = sender.send(answer);
        }
    }

    /// Stop waiting for an answer, as a call does that was cancelled.
    pub fn forget(&self, id: i64) {
        self.state().waiting.remove(&id);
    }

    /// Whether the input ended. Nothing can be told to a client that closed its side.
    pub fn is_closed(&self) -> bool {
        self.state().closed
    }

    /// The input ended: every call that waits gets [`Answer::Closed`], and so does every later one.
    pub fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        for (_, sender) in state.waiting.drain() {
            let _ = sender.send(Answer::Closed);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn identifiers_count_up_from_one_and_an_answer_finds_its_request() {
        let channel = BackChannel::default();
        let (first, mut first_answer) = channel.register();
        let (second, mut second_answer) = channel.register();
        assert_eq!((first, second), (1, 2));

        channel.resolve(&json!(2), Answer::Result(json!({"roots": []})));
        assert_eq!(first_answer.try_recv().ok(), None);
        assert_eq!(
            second_answer.try_recv().ok(),
            Some(Answer::Result(json!({"roots": []})))
        );
        channel.resolve(&json!(2), Answer::Error);
    }

    #[test]
    fn a_string_that_spells_the_integer_finds_the_request_and_other_identifiers_do_not() {
        let channel = BackChannel::default();
        let (_, mut answer) = channel.register();
        for stray in [
            json!("x"),
            json!(1.5),
            json!(true),
            json!(null),
            json!(7),
            json!("1.0"),
        ] {
            channel.resolve(&stray, Answer::Error);
        }
        assert_eq!(answer.try_recv().ok(), None);
        channel.resolve(&json!(" 1 "), Answer::Error);
        assert_eq!(answer.try_recv().ok(), Some(Answer::Error));
    }

    #[test]
    fn closing_wakes_the_waiting_calls_and_the_later_ones() {
        let channel = BackChannel::default();
        let (_, mut waiting) = channel.register();
        assert!(!channel.is_closed());
        channel.close();
        assert!(channel.is_closed());
        assert_eq!(waiting.try_recv().ok(), Some(Answer::Closed));
        let (_, mut later) = channel.register();
        assert_eq!(later.try_recv().ok(), Some(Answer::Closed));
    }

    #[test]
    fn a_call_that_gave_up_leaves_nothing_to_answer() {
        let channel = BackChannel::default();
        let (id, mut answer) = channel.register();
        channel.forget(id);
        channel.resolve(&json!(id), Answer::Error);
        assert!(answer.try_recv().is_err());
    }
}
