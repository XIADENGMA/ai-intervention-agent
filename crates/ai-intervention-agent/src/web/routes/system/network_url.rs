//! `GET /api/system/network-base-url-status`: how other devices can reach this Web UI.
//!
//! The settings panel asks before it offers Bark and cross-device notifications. The answer says
//! which base URL a link would get, whether that URL points at this computer, and a LAN address
//! to use in place of it. Any visitor that the access list lets in may ask. The fields are
//! diagnostics and hold no secret.

use axum::Router;
use axum::extract::State;
use axum::response::Response;
use serde_json::{Value, json};

use super::host_reply::{crashed, success};
use crate::mcp::urls::is_loopback_url;
use crate::service::mdns::network::NetworkProbe;
use crate::web::limiter::Policy;
use crate::web::routes::get;
use crate::web::state::AppState;
use crate::web::system_host::Services;
use crate::web::system_host::base_url::{
    OwnAddress, Sections, resolve_external_base_url, suggest_lan_base_url,
};
use crate::web::system_host::config_view;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/system/network-base-url-status",
        get(network_base_url_status, Policy::Per("60 per minute")),
    )
}

/// `network_base_url_status`. The 500 answer of Python, for a probe that raised, has no
/// counterpart: nothing in the probe can fail past the places that already give a fallback.
async fn network_base_url_status(
    State(state): State<AppState>,
    Services(services): Services,
) -> Response {
    // Reading the network cards and the default route can block.
    let run = tokio::task::spawn_blocking(move || status(&state, services.network.as_ref())).await;
    match run {
        Ok(body) => success(&body),
        Err(error) => crashed("network-base-url-status", &error),
    }
}

/// The diagnostics for the address and port that this Web UI listens on. The port is the real
/// one: the MCP process may have started the Web UI on another port than `web_ui.port`, and the
/// links that it makes use the real one.
fn status(state: &AppState, network: &dyn NetworkProbe) -> Value {
    let web_ui = config_view::section(&state.config, "web_ui");
    let mdns = config_view::section(&state.config, "mdns");
    let network_security = config_view::section(&state.config, "network_security");
    let sections = Sections {
        web_ui: &web_ui,
        mdns: &mdns,
        network_security: &network_security,
    };
    let own = OwnAddress {
        host: &state.host,
        port: i64::from(state.port),
        external_base_url: &state.settings.external_base_url,
    };

    let effective = resolve_external_base_url(Some(&own), &sections, false);
    let external_safe = resolve_external_base_url(Some(&own), &sections, true);
    let is_loopback = !effective.is_empty() && is_loopback_url(&effective);
    let port = own.port;

    let suggested_lan = if is_loopback || external_safe.is_empty() {
        suggest_lan_base_url(port, &sections, network).unwrap_or_default()
    } else {
        String::new()
    };
    let recommendation = if !is_loopback && !external_safe.is_empty() {
        "ok"
    } else if !suggested_lan.is_empty() {
        "configure_external_base_url"
    } else {
        "bind_lan_interface"
    };
    json!({
        "success": true,
        "effective_base_url": effective,
        "is_loopback": is_loopback,
        "external_safe_base_url": external_safe,
        "suggested_lan_base_url": suggested_lan,
        "recommendation": recommendation,
        "port": port,
    })
}
