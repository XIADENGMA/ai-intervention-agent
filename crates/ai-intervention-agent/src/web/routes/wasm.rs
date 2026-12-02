//! `GET /static/js/wasm/{name}`: the three files of the WebAssembly page.
//!
//! Python has no route for them. `/static/js/<filename>` does not match a slash, so the path
//! falls to the `static` endpoint of Flask, which finds no such folder and answers 404. This
//! module keeps that answer for everything it does not serve. With the flag off, and for every
//! name that is not one of the three, it hands the request to the static routes, so the 404 is
//! theirs byte for byte.
//!
//! The pattern takes everything below the folder, and the module decides on the decoded path of
//! the request, as Flask routes on it. The router tries this pattern before the generic
//! `/static/{*rest}`. The path is public like the rest of `/static/js/`: the token wall exempts
//! the prefix, and the route is exempt from the rate limit like every static route.

use axum::Router;
use axum::extract::{Extension, Request, State};
use axum::http::request::Parts;
use axum::response::Response;

use super::static_files;
use crate::assets::compress;
use crate::assets::serve::Ask;
use crate::web::environ::RequestFacts;
use crate::web::limiter::Policy;
use crate::web::state::AppState;

const PATTERN: &str = "/static/js/wasm/{*name}";
const PREFIX: &str = "/static/js/wasm/";

pub fn routes() -> Router<AppState> {
    Router::new().route(PATTERN, super::get(serve, Policy::Exempt))
}

async fn serve(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    request: Request,
) -> Response {
    let (parts, _body) = request.into_parts();
    answer(&state, &facts, &parts)
}

/// The file when the flag is on and the name is one of the three, else what the static routes
/// answer. The compression hook of the Python server runs on a file like on any other.
fn answer(state: &AppState, facts: &RequestFacts, parts: &Parts) -> Response {
    let ask = Ask::from_request(&parts.method, &parts.headers);
    let sent = state.settings.wasm_ui.build().and_then(|build| {
        let name = facts.view.path.strip_prefix(PREFIX)?;
        build.send(name, &ask)
    });
    match sent {
        Some(Ok(sent)) => compress::after_request(sent, &ask).into_response(),
        Some(Err(error)) => static_files::failure(error, facts, &ask),
        None => static_files::respond(state, facts, parts),
    }
}
