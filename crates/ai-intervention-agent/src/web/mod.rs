//! The Web UI server.
//!
//! `routes` holds one module per route group. `headers` is the outermost middleware: it names the
//! client, makes the CSP nonce, and puts the security, CORS and rate-limit headers on every
//! reply. `limiter` is the fixed-window rate limiter that routes opt into through a
//! [`limiter::Policy`]. `events` is the server-sent-event bus. `state` is what handlers share.

pub mod accept;
pub mod access;
pub mod auth;
pub mod cookie;
pub mod events;
pub mod headers;
pub mod hosts;
pub mod json;
pub mod limiter;
pub mod messages;
pub mod net;
pub mod origin;
pub mod pages;
pub mod routes;
pub mod state;
pub mod urlsplit;

use std::net::SocketAddr;

use axum::{Router, middleware};
use tokio::net::TcpListener;

pub use state::AppState;

/// The router with its middleware, ready to serve.
pub fn app(state: AppState) -> Router {
    routes::router()
        .layer(middleware::from_fn_with_state(
            state.clone(),
            headers::apply,
        ))
        .with_state(state)
}

/// Serve until SIGINT or SIGTERM.
pub async fn serve(state: AppState, listener: TcpListener) -> anyhow::Result<()> {
    let service = app(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut term) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            term.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}
