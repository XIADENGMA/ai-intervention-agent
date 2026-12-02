//! `GET /api/events`: the stream of server-sent events.
//!
//! The page, the VS Code panel and the MCP server read this stream to learn that a task changed.
//! The route limits itself to 300 per minute, which is the rate of `/api/tasks`, because a
//! browser that loses its network opens a new stream each time it reconnects.

use axum::Router;
use axum::body::Body;
use axum::extract::{Extension, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;

use super::get;
use crate::config::pyint::parse_int;
use crate::pycompat;
use crate::web::environ::{RequestFacts, RequestView};
use crate::web::guard::open_stream_guard;
use crate::web::limiter::Policy;
use crate::web::sse::stream::frames;
use crate::web::state::AppState;

const CONTENT_TYPE: &str = "text/event-stream; charset=utf-8";

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/events", get(events, Policy::Per("300 per minute")))
}

/// `sse_events`.
///
/// A `HEAD` request gets the head and nothing else. It must not join the bus: nobody would ever
/// read its queue, and the bus would hold it until 48 later events cut it off.
async fn events(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
) -> Response {
    let view = &facts.view;
    if view.method == "HEAD" {
        return answer(Body::empty());
    }

    state.events.ensure_task_forwarding(&state.tasks);
    state.events.settle().await;
    let after_id = requested_after_id(view);
    let guard = open_stream_guard(&state, view, &facts);
    let subscription = state.events.subscribe(after_id);
    answer(Body::from_stream(frames(
        state.events.clone(),
        subscription,
        guard,
    )))
}

/// The head of the answer. It names no `Connection`: a server that speaks to a gateway has no
/// business with that header, and Waitress refuses a response that sets it.
fn answer(body: Body) -> Response {
    let mut response = Response::new(body);
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(CONTENT_TYPE));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}

/// The id after which the client wants the events again, from `last_event_id` in the query or
/// the `Last-Event-ID` header, the query first. Text that is no whole number above zero counts as
/// no id: a negative id and zero ask for nothing, and so does text that `int()` refuses.
fn requested_after_id(view: &RequestView) -> Option<i64> {
    let raw = view
        .query_first("last_event_id")
        .filter(|value| !value.is_empty())
        .or_else(|| {
            view.header("last-event-id")
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        })?;
    let value = parse_int(pycompat::strip(&raw))?;
    (value > 0).then(|| i64::try_from(value).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use axum::http::{HeaderMap, HeaderValue, Method, Uri};

    use super::*;

    fn view(target: &str, last_event_id: Option<&[u8]>) -> RequestView {
        let mut headers = HeaderMap::new();
        if let Some(value) = last_event_id {
            headers.insert(
                "last-event-id",
                HeaderValue::from_bytes(value).expect("header value"),
            );
        }
        let peer: SocketAddr = "127.0.0.1:1".parse().expect("peer");
        RequestView::new(
            &Method::GET,
            &target.parse::<Uri>().expect("target"),
            &headers,
            peer,
        )
        .expect("a request target")
    }

    #[test]
    fn the_query_wins_over_the_header() {
        let both = view("/api/events?last_event_id=7", Some(b"9"));
        assert_eq!(requested_after_id(&both), Some(7));
        let header_only = view("/api/events", Some(b"9"));
        assert_eq!(requested_after_id(&header_only), Some(9));
    }

    #[test]
    fn an_empty_query_value_falls_back_to_the_header() {
        let empty = view("/api/events?last_event_id=", Some(b"4"));
        assert_eq!(requested_after_id(&empty), Some(4));
        let none = view("/api/events?last_event_id=", None);
        assert_eq!(requested_after_id(&none), None);
    }

    #[test]
    fn text_that_is_no_positive_whole_number_is_no_id() {
        for text in ["0", "-3", "abc", "1.5", "0x10", "1e3", " ", "1 2", "--1"] {
            let target = format!("/api/events?last_event_id={}", text.replace(' ', "%20"));
            assert_eq!(requested_after_id(&view(&target, None)), None, "{text:?}");
        }
    }

    #[test]
    fn python_int_rules_apply() {
        for (text, want) in [
            ("+5", 5),
            ("%205%20", 5),
            ("1_000", 1000),
            ("%D9%A3", 3),
            ("007", 7),
        ] {
            let target = format!("/api/events?last_event_id={text}");
            assert_eq!(
                requested_after_id(&view(&target, None)),
                Some(want),
                "{text}"
            );
        }
    }

    #[test]
    fn a_huge_id_stays_huge() {
        let big = view("/api/events?last_event_id=99999999999999999999999999", None);
        assert_eq!(requested_after_id(&big), Some(i64::MAX));
    }
}
