//! A reader of `GET /api/events`, the stream that an open page listens to.

use std::io::{BufRead, BufReader};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use reqwest::blocking::Client;

/// One event of the stream: the name after `event:` and the text after `data:`.
#[derive(Debug, Clone)]
pub struct Frame {
    pub event: String,
    pub data: String,
}

/// An open stream. A thread reads it, so the test can do other things while events come.
pub struct EventStream {
    frames: Receiver<Frame>,
    seen: Vec<String>,
}

impl EventStream {
    /// Open the stream of the Web UI on `port`. It comes back when the head of the answer is here,
    /// and by then the bus of the Web UI has the new reader.
    pub fn open(port: u16) -> Self {
        // No timeout: the whole answer is one body that stays open.
        let client = Client::builder()
            .no_proxy()
            .timeout(None)
            .build()
            .expect("an HTTP client");
        let reply = client
            .get(format!("http://127.0.0.1:{port}/api/events"))
            .send()
            .expect("the stream opens");
        assert_eq!(reply.status(), 200, "the stream answered");
        let (sender, frames) = mpsc::channel();
        std::thread::spawn(move || {
            let mut event = String::new();
            let mut data = String::new();
            for line in BufReader::new(reply).lines().map_while(Result::ok) {
                if let Some(name) = line.strip_prefix("event: ") {
                    name.clone_into(&mut event);
                } else if let Some(text) = line.strip_prefix("data: ") {
                    text.clone_into(&mut data);
                } else if line.is_empty() {
                    // A comment and a retry line end with an empty line and no event name.
                    if !event.is_empty() {
                        let frame = Frame {
                            event: std::mem::take(&mut event),
                            data: std::mem::take(&mut data),
                        };
                        if sender.send(frame).is_err() {
                            return;
                        }
                    }
                    event.clear();
                    data.clear();
                }
            }
        });
        Self {
            frames,
            seen: Vec::new(),
        }
    }

    /// The next event with this name. Other events are passed over. `logs` says what the
    /// processes wrote, for the message of a wait that fails.
    pub fn wait_for(&mut self, name: &str, within: Duration, logs: impl Fn() -> String) -> Frame {
        let deadline = Instant::now() + within;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.frames.recv_timeout(left) {
                Ok(frame) if frame.event == name => return frame,
                Ok(frame) => self.seen.push(frame.event),
                Err(RecvTimeoutError::Timeout) => panic!(
                    "no {name:?} event in {within:?}. Events passed over: {:?}\n{}",
                    self.seen,
                    logs()
                ),
                Err(RecvTimeoutError::Disconnected) => panic!(
                    "the stream closed before a {name:?} event. Events passed over: {:?}\n{}",
                    self.seen,
                    logs()
                ),
            }
        }
    }

    /// The events that came, up to now, with this name.
    pub fn drain(&mut self, name: &str) -> usize {
        let mut count = 0;
        while let Ok(frame) = self.frames.try_recv() {
            if frame.event == name {
                count += 1;
            } else {
                self.seen.push(frame.event);
            }
        }
        count
    }
}
