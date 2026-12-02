//! The probe: how the request pipeline learns what the router knows about a request.
//!
//! Flask runs its hooks in a fixed order, and the order needs the route before any hook runs: the
//! default rate limit counts a request that the access list then refuses, and it needs the
//! rate-limit policy of the route. axum cannot list its routes, so the pipeline asks the router.
//! It sends an `OPTIONS` request that carries a [`Probe`] with the decoded path. A route made
//! with [`limited`](super::limiter::limited) answers with its policy and the list of its
//! methods, and runs no handler.
//!
//! The patterns of axum take more paths than the rules of Flask. A catch-all takes a rest that
//! starts with a slash, a capture takes an empty segment, and no capture checks a converter such
//! as `<int:index>`. A route made with [`limited_if`](super::limiter::limited_if) therefore asks
//! its [`Accepts`] function whether Flask's URL map would take the path. When it would not, the
//! route answers like the fallback of the router: [`NotMatched`], which the pipeline turns into
//! the 404 of a path without a route, or into the retry on the merged slashes.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use super::limiter::Policy;

/// The marker on the request that the pipeline sends to learn about a route.
#[derive(Debug, Clone)]
pub(super) struct Probe {
    /// The decoded path, as Flask's `request.path` has it.
    pub path: String,
}

/// What a route says when it takes the path. It rides on the answer to a probe.
#[derive(Debug, Clone, Copy)]
pub(super) struct Matched {
    pub policy: Policy,
    pub scope: u32,
}

/// Set on the answer to a probe when no route takes the path.
#[derive(Debug, Clone, Copy)]
pub(super) struct NotMatched;

/// The answer of a route that takes the path.
pub(super) fn matched(policy: Policy, scope: u32) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.extensions_mut().insert(Matched { policy, scope });
    response
}

/// The answer of a route that does not take the path, and of the fallback of the router.
pub(super) fn not_matched() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    response.extensions_mut().insert(NotMatched);
    response
}

/// A path that a pattern of axum took, as the route sees it when it decides about Flask.
pub struct Candidate<'a> {
    /// The decoded path.
    pub path: &'a str,
    params: Vec<(&'a str, &'a str)>,
}

impl<'a> Candidate<'a> {
    pub(super) fn new(path: &'a str, params: Vec<(&'a str, &'a str)>) -> Self {
        Self { path, params }
    }

    /// The decoded value that the pattern captured under `name`.
    pub fn param(&self, name: &str) -> Option<&'a str> {
        self.params
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| *value)
    }
}

/// Says whether Flask's URL map has a rule for the path that the pattern of the route took.
pub type Accepts = fn(&Candidate<'_>) -> bool;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_candidate_gives_the_capture_by_name() {
        let candidate = Candidate::new("/a/b/c", vec![("one", "b"), ("two", "c")]);
        assert_eq!(candidate.param("one"), Some("b"));
        assert_eq!(candidate.param("two"), Some("c"));
        assert_eq!(candidate.param("three"), None);
        assert_eq!(candidate.path, "/a/b/c");
    }

    #[test]
    fn the_two_answers_carry_their_markers() {
        let yes = matched(Policy::Exempt, 7);
        assert!(
            yes.extensions()
                .get::<Matched>()
                .is_some_and(|m| m.scope == 7)
        );
        assert!(yes.extensions().get::<NotMatched>().is_none());
        let no = not_matched();
        assert_eq!(no.status(), StatusCode::NOT_FOUND);
        assert!(no.extensions().get::<NotMatched>().is_some());
    }
}
