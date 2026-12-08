//! The Web UI server.
//!
//! `pipeline` is the outermost layer, and `probe` is how it asks a route what Flask would do. It
//! does what Flask does around a view: the hooks before it (rate limit, access list,
//! cross-origin check, token wall), the routing errors, and the hooks after it (security
//! headers, rate-limit headers, `Vary`, CORS). `routes` holds one module per route group. The
//! rest is what the pipeline is made of: `access`, `hosts`, `origin` and `guard` decide who may
//! pass, `auth` and `cookie` are the token wall, `headers`, `cors`, `errors` and `pages` write
//! the answers, `body` and `json` read request bodies, `limiter` is the fixed-window rate
//! limiter that routes opt into through a [`limiter::Policy`], `tls` closes a TLS handshake on
//! the HTTP port, `linger` keeps a closing connection open until the client has sent the rest of
//! its upload, and `sse` is the server-sent-event bus. `state` is what handlers share,
//! `single_task` is the one question that the process was started for, `config_sync` carries a
//! change of the config to the running parts, and `run` is the life of the process.

pub mod accept;
pub mod access;
pub mod answers;
pub mod auth;
pub mod body;
pub mod config_persistence;
pub mod config_sync;
pub mod cookie;
pub mod cors;
pub mod countdown;
pub mod environ;
pub mod errors;
pub mod guard;
pub mod headers;
pub mod hosts;
pub mod json;
pub mod lease;
pub mod limiter;
pub mod linger;
pub mod messages;
pub mod net;
pub mod notify_settings;
pub mod origin;
pub mod pages;
mod pipeline;
pub mod probe;
pub mod prometheus;
pub mod remote_environment;
pub mod routes;
pub mod run;
pub mod single_task;
pub mod sse;
pub mod state;
pub mod system_common;
pub mod system_health;
pub mod system_host;
pub mod task_view;
pub mod tls;
pub mod uploads;
pub mod urlsplit;
pub mod wasm_ui;

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::serve::ListenerExt;
use tokio::net::TcpListener;
use tokio::sync::watch;

pub use state::AppState;

/// How long open connections get to finish after a stop was asked for. A stream of server-sent
/// events never finishes by itself, so the server cannot wait for it.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// The router with the request pipeline around it, ready to serve.
pub fn app(state: AppState) -> Router {
    pipeline::app(state)
}

/// Serve until SIGINT or SIGTERM, or until a handler calls `shutdown_server`.
pub async fn serve(state: AppState, listener: TcpListener) -> anyhow::Result<()> {
    guard::announce_token_wall(&state);
    // `tap_io` gives the listener the `ConnectInfo<SocketAddr>` that the handlers read.
    let vetted = tls::vet(listener, std::sync::Arc::clone(&state.clock))?.tap_io(|_| {});
    let service = app(state.clone()).into_make_service_with_connect_info::<SocketAddr>();

    let (stopped, mut stop_wait) = watch::channel(false);
    let mut graceful_wait = stop_wait.clone();
    tokio::spawn(async move {
        stop_requested(&state).await;
        let _ = stopped.send(true);
    });
    let graceful = async move {
        let _ = graceful_wait.wait_for(|stopped| *stopped).await;
    };
    let grace_over = async move {
        let _ = stop_wait.wait_for(|stopped| *stopped).await;
        tokio::time::sleep(SHUTDOWN_GRACE).await;
    };

    let serving = axum::serve(vetted, service).with_graceful_shutdown(graceful);
    tokio::select! {
        result = serving => result?,
        () = grace_over => tracing::info!("stopping with connections still open"),
    }
    Ok(())
}

/// A signal of the operating system, or the call of `shutdown_server`.
async fn stop_requested(state: &AppState) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut term) => {
                term.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
        () = state.shutdown_requested() => {}
    }
}
