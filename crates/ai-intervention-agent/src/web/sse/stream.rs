//! The body of `GET /api/events`: the `generate()` function of Python.
//!
//! The body starts with a comment frame, then sends the frames of one subscription. A stream that
//! has been quiet for 25 seconds sends a heartbeat. The stream ends when the bus cuts the
//! subscriber off, or when the token wall no longer accepts what the client showed at the start.

use std::convert::Infallible;
use std::pin::Pin;
use std::time::Duration;

use axum::body::Bytes;
use futures_util::Stream;
use futures_util::stream;

use crate::web::guard::StreamGuard;

use super::bus::{EventBus, Next, Subscription};
use super::format;

/// How long a stream waits for a frame before it sends a heartbeat.
pub const HEARTBEAT_AFTER: Duration = Duration::from_secs(25);

/// The chunks of a response body.
pub type Frames = Pin<Box<dyn Stream<Item = Result<Bytes, Infallible>> + Send>>;

/// The stream of `subscription`. `guard` is the token wall for a client that is not on this
/// computer. It is asked again before each frame that is sent, because the token may change
/// while the stream is open.
///
/// Dropping the stream drops the subscription, which takes the queue off the bus.
pub fn frames(bus: EventBus, subscription: Subscription, guard: Option<StreamGuard>) -> Frames {
    frames_checked(
        bus,
        subscription,
        guard.map(|guard| move || guard.may_continue()),
    )
}

/// [`frames`] with the question of the wall given as a function, which a test can answer.
pub fn frames_checked<F>(
    bus: EventBus,
    subscription: Subscription,
    may_continue: Option<F>,
) -> Frames
where
    F: Fn() -> bool + Send + 'static,
{
    let run = Run {
        bus,
        subscription,
        may_continue,
        started: false,
    };
    Box::pin(stream::unfold(run, |mut run| async move {
        let frame = run.next_frame().await?;
        Some((Ok(Bytes::from(frame)), run))
    }))
}

struct Run<F> {
    bus: EventBus,
    subscription: Subscription,
    may_continue: Option<F>,
    started: bool,
}

impl<F: Fn() -> bool> Run<F> {
    fn may_continue(&self) -> bool {
        self.may_continue.as_ref().is_none_or(|ask| ask())
    }

    /// The next chunk, or `None` where the generator returns.
    async fn next_frame(&mut self) -> Option<String> {
        if !self.started {
            self.started = true;
            return Some(format::CONNECTED_FRAME.to_owned());
        }
        match self.subscription.next(HEARTBEAT_AFTER).await {
            Next::TimedOut => {
                if !self.may_continue() {
                    return None;
                }
                self.bus.bump_heartbeat();
                let payload = format::heartbeat_payload(self.bus.unix_seconds());
                Some(format::heartbeat_frame(&payload))
            }
            Next::Disconnected => None,
            Next::Event(event) => {
                if !self.may_continue() {
                    return None;
                }
                if let Some(emitted) = event.emit_ns {
                    self.bus.record_latency_ns(self.bus.now_ns() - emitted);
                }
                Some(format::event_frame(
                    event.id,
                    &event.event_type,
                    &event.serialized,
                ))
            }
        }
    }
}
