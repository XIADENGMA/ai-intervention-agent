//! What every handler can reach.

use std::ops::Deref;
use std::sync::Arc;
use std::time::Instant;

use super::events::EventBus;
use super::limiter::Limiter;

/// Cheap to clone: it is one `Arc`.
#[derive(Clone)]
pub struct AppState(Arc<Shared>);

pub struct Shared {
    /// The address the server was told to listen on.
    pub host: String,
    pub port: u16,
    pub limiter: Limiter,
    pub events: EventBus,
    pub started_at: Instant,
}

impl AppState {
    pub fn new(host: String, port: u16) -> Self {
        Self(Arc::new(Shared {
            host,
            port,
            limiter: Limiter::new(),
            events: EventBus::new(),
            started_at: Instant::now(),
        }))
    }
}

impl Deref for AppState {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.0
    }
}
