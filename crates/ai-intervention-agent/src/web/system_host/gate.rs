//! Who may use the sensitive system routes: `_is_loopback_request`, `_is_api_token_authorized`
//! and `_is_authorized`.
//!
//! The routes of this group answer 403 for a visitor who is not on this computer. A visitor
//! with the API token passes on most of them. Rotating the token and reading its age are the
//! two that never take the token: a stolen token must not be able to replace itself.

use crate::web::auth::{extract_presented_token, token_matches};
use crate::web::environ::RequestFacts;
use crate::web::guard::configured_api_token;
use crate::web::state::AppState;

/// `_resolve_loopback_ips()`: the client addresses that count as this computer. It is a plain
/// set of texts, not the address rules of the token wall.
const LOOPBACK_CLIENTS: [&str; 4] = ["127.0.0.1", "::1", "localhost", "::ffff:127.0.0.1"];

/// `_is_loopback_request`: the visitor is on this computer. A visitor who comes through a proxy
/// on this computer does not count, and neither does one that the proxy did not name.
pub fn is_loopback_request(facts: &RequestFacts) -> bool {
    !facts.visitor_is_hidden && LOOPBACK_CLIENTS.contains(&facts.client_ip.as_str())
}

/// `_is_api_token_authorized`: the request shows the configured token. With no token configured
/// nothing matches.
pub fn is_api_token_authorized(state: &AppState, facts: &RequestFacts) -> bool {
    let view = &facts.view;
    let presented =
        extract_presented_token(view.header("authorization"), view.header("x-api-token"));
    token_matches(&configured_api_token(state), &presented)
}

/// `_is_authorized`: on this computer, or with the token.
pub fn is_authorized(state: &AppState, facts: &RequestFacts) -> bool {
    is_loopback_request(facts) || is_api_token_authorized(state, facts)
}
