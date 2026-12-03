//! The routes that belong to no group of their own: the settings of the page, the stop of the
//! server, the capabilities and the clock, the language, the skills and the API docs page.

use axum::Router;

use super::{apidocs, capabilities, close, config_api, language, skills, time};
use crate::i18n::detect_request_lang;
use crate::web::environ::RequestFacts;
use crate::web::state::AppState;

/// Every route of the group. `/api/health` stays with its own module.
pub fn misc_router() -> Router<AppState> {
    Router::new()
        .merge(apidocs::routes())
        .merge(capabilities::routes())
        .merge(close::routes())
        .merge(config_api::routes())
        .merge(language::routes())
        .merge(skills::routes())
        .merge(time::routes())
}

/// The language of an answer (`msg()` in Python): the `Accept-Language` header if it names a
/// language of the page, else the setting `web_ui.language` unless it is `auto`, else English.
pub(super) fn request_lang(state: &AppState, facts: &RequestFacts) -> &'static str {
    let configured = state.config.snapshot().web_ui.language.clone();
    detect_request_lang(facts.view.header("accept-language"), &configured)
}
