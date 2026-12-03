//! Which era a connection speaks, and the frames that arrive before that is known.
//!
//! The SDK reads the input up to the first request. That request decides the era, once. The
//! handshake era is the default: the new era needs a request that is not `initialize` and holds
//! the version key in `_meta`. A client may stamp the envelope on `initialize`, and the
//! connection stays in the handshake era, because the new era has no handshake.
//!
//! What came before the first request is not lost. The SDK keeps the first eight frames and
//! hands them to the loop of the era in the order they came, with the request last. A frame is
//! any line of input: a notification, an answer, a blank line, a line that is no JSON-RPC. The
//! ninth and later frames are dropped, and a request is never dropped. A connection that ends
//! before its first request is a handshake connection.

use crate::mcp::rpc::{Incoming, Request};

use super::envelope::has_envelope;

/// How many frames before the first request the SDK keeps.
pub const KEPT_FRAMES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Era {
    Handshake,
    Modern,
}

impl Era {
    /// The era that this request opens.
    pub fn opened_by(request: &Request) -> Self {
        if request.method != "initialize" && has_envelope(request.params.as_ref()) {
            Self::Modern
        } else {
            Self::Handshake
        }
    }
}

/// The start of a connection: the frames kept so far, and the era once a request has decided it.
#[derive(Debug, Default)]
pub struct Opening {
    kept: Vec<Incoming>,
    era: Option<Era>,
}

impl Opening {
    /// Take one frame. The answer is the era and the frames to handle in it, in order, or
    /// `None` while the era is open: the frame is then kept, or dropped when eight are kept.
    pub fn take(&mut self, frame: Incoming) -> Option<(Era, Vec<Incoming>)> {
        if let Some(era) = self.era {
            return Some((era, vec![frame]));
        }
        let opened = match &frame {
            Incoming::Request(request) => Some(Era::opened_by(request)),
            _ => None,
        };
        let Some(era) = opened else {
            if self.kept.len() < KEPT_FRAMES {
                self.kept.push(frame);
            }
            return None;
        };
        self.era = Some(era);
        let mut frames = std::mem::take(&mut self.kept);
        frames.push(frame);
        Some((era, frames))
    }

    /// The input ended. Without a request the connection is a handshake connection, and it
    /// handles the frames that it kept.
    pub fn end(&mut self) -> Vec<Incoming> {
        std::mem::take(&mut self.kept)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::mcp::modern::envelope::PROTOCOL_VERSION_KEY;
    use crate::mcp::rpc::Notification;

    fn request(id: i64, method: &str, params: Option<Value>) -> Incoming {
        Incoming::Request(Request {
            id: json!(id),
            method: method.to_owned(),
            params: params.and_then(|params| match params {
                Value::Object(map) => Some(map),
                _ => None,
            }),
        })
    }

    fn enveloped(id: i64, method: &str) -> Incoming {
        request(
            id,
            method,
            Some(json!({"_meta": {PROTOCOL_VERSION_KEY: "2026-07-28"}})),
        )
    }

    fn note() -> Incoming {
        Incoming::Notification(Notification {
            method: "notifications/foo".to_owned(),
            params: None,
        })
    }

    /// The era that was picked, the number of frames handed over, and whether the request came
    /// last. `None` while no request has come.
    type Decision = Option<(Era, usize, bool)>;

    fn feed(frames: Vec<Incoming>) -> Decision {
        let mut opening = Opening::default();
        let mut decided = None;
        for frame in frames {
            if let Some((era, handed)) = opening.take(frame) {
                let last_is_request = matches!(handed.last(), Some(Incoming::Request(_)));
                decided = Some((era, handed.len(), last_is_request));
                break;
            }
        }
        decided
    }

    #[test]
    fn the_first_request_decides_the_era() {
        let cases: Vec<(&str, Vec<Incoming>, Decision)> = vec![
            (
                "a plain request",
                vec![request(1, "tools/list", None)],
                Some((Era::Handshake, 1, true)),
            ),
            (
                "a request with the envelope",
                vec![enveloped(1, "tools/list")],
                Some((Era::Modern, 1, true)),
            ),
            (
                "initialize with the envelope",
                vec![enveloped(1, "initialize")],
                Some((Era::Handshake, 1, true)),
            ),
            (
                "a version key that is null",
                vec![request(
                    1,
                    "ping",
                    Some(json!({"_meta": {PROTOCOL_VERSION_KEY: null}})),
                )],
                Some((Era::Modern, 1, true)),
            ),
            (
                "capabilities without the version",
                vec![request(
                    1,
                    "ping",
                    Some(json!({"_meta": {"io.modelcontextprotocol/clientCapabilities": {}}})),
                )],
                Some((Era::Handshake, 1, true)),
            ),
            ("notes only", vec![note(), note(), Incoming::Ignored], None),
            (
                "seven notes and then the envelope",
                [vec![note(); 7], vec![enveloped(1, "tools/list")]].concat(),
                Some((Era::Modern, 8, true)),
            ),
            (
                "eight frames are kept and the request makes nine",
                [vec![note(); 8], vec![enveloped(1, "tools/list")]].concat(),
                Some((Era::Modern, 9, true)),
            ),
            (
                "the ninth frame and the later ones are dropped",
                [vec![note(); 12], vec![request(1, "tools/list", None)]].concat(),
                Some((Era::Handshake, 9, true)),
            ),
            (
                "blank lines and broken lines count as frames",
                [
                    vec![Incoming::Ignored; 8],
                    vec![request(1, "tools/list", None)],
                ]
                .concat(),
                Some((Era::Handshake, 9, true)),
            ),
        ];
        for (name, frames, expected) in cases {
            assert_eq!(feed(frames), expected, "{name}");
        }
    }

    #[test]
    fn a_dropped_frame_never_comes_back() {
        let mut opening = Opening::default();
        for index in 0..10 {
            let frame = Incoming::Notification(Notification {
                method: format!("notifications/n{index}"),
                params: None,
            });
            assert!(opening.take(frame).is_none());
        }
        let (era, frames) = opening
            .take(request(1, "tools/list", None))
            .expect("the request decides");
        assert_eq!(era, Era::Handshake);
        let methods: Vec<String> = frames
            .iter()
            .filter_map(|frame| match frame {
                Incoming::Notification(note) => Some(note.method.clone()),
                _ => None,
            })
            .collect();
        let expected: Vec<String> = (0..8)
            .map(|index| format!("notifications/n{index}"))
            .collect();
        assert_eq!(methods, expected);
    }

    #[test]
    fn after_the_decision_each_frame_goes_through_alone() {
        let mut opening = Opening::default();
        let (era, _) = opening.take(enveloped(1, "tools/list")).expect("decided");
        assert_eq!(era, Era::Modern);
        // A plain request does not change an era that is decided.
        let (era, frames) = opening
            .take(request(2, "tools/list", None))
            .expect("decided");
        assert_eq!(era, Era::Modern);
        assert_eq!(frames.len(), 1);
        let (era, frames) = opening.take(note()).expect("decided");
        assert_eq!((era, frames.len()), (Era::Modern, 1));
    }

    #[test]
    fn a_connection_that_ends_early_hands_over_what_it_kept_to_the_handshake() {
        let mut opening = Opening::default();
        for _ in 0..11 {
            assert!(opening.take(note()).is_none());
        }
        assert_eq!(opening.end().len(), KEPT_FRAMES);
        assert!(opening.end().is_empty());

        let mut opening = Opening::default();
        assert!(opening.end().is_empty());
    }
}
