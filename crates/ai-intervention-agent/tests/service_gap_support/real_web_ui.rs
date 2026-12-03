//! The Web UI of this crate on a real port of the loopback, with a task queue of its own.
//!
//! Python serves the Flask app with `make_server`, and `/api/close` stops that server and not the
//! test process. Here the server is a task of the test, and `/api/close` ends it.

use std::time::Duration;

use ai_intervention_agent::config::Config;
use ai_intervention_agent::web::{self, AppState};
use tokio::net::TcpListener;

use super::eventually;

const LOCAL: &str = "127.0.0.1";

pub struct RealWebUi {
    pub port: u16,
    pub state: AppState,
    server: tokio::task::JoinHandle<anyhow::Result<()>>,
}

impl RealWebUi {
    pub async fn start() -> Self {
        let listener = TcpListener::bind((LOCAL, 0)).await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let state = AppState::for_tests_on(LOCAL, port, Config::default());
        let server = tokio::spawn(web::serve(state.clone(), listener));
        Self {
            port,
            state,
            server,
        }
    }

    /// Does the server still run? The port says nothing here: the Web UI that replaces this one
    /// takes the same port.
    pub fn listening(&self) -> bool {
        !self.server.is_finished()
    }

    /// The server needs a moment to end after it answered `/api/close`. Python stops its server
    /// inside the request, so there the end is immediate.
    pub async fn ended(&self) -> bool {
        eventually(|| self.server.is_finished()).await
    }

    pub async fn finish(self) {
        self.state.shutdown_server();
        let _ = tokio::time::timeout(Duration::from_secs(10), self.server).await;
    }
}
