//! A fixed-window rate limiter, per client and per route.
//!
//! A route picks a [`Policy`] with [`limited`]. Python gives every endpoint the default limits
//! unless it is exempt or names a limit of its own, and so does this module: a route that was not
//! made with [`limited`] counts as [`Policy::Default`].
//!
//! The default limits run in the request pipeline, before the checks that refuse a client, as the
//! `before_request` hook of the Python limiter does. The pipeline learns the policy of a route by
//! asking the router, without running a handler (see [`probe`](super::probe)): the layer that
//! [`limited`] puts around the route answers the probe with the policy. A named limit runs inside
//! the route, after the checks, as the decorator does.
//!
//! A reply reports the limit that is closest to running out: a refusal beats a pass, of two
//! refusals the one that lifts later, of two passes the one with fewer calls left.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::extract::rejection::RawPathParamsRejection;
use axum::extract::{RawPathParams, Request};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::MethodRouter;
use serde_json::json;

use super::environ::RequestFacts;
use super::errors;
use super::probe::{self, Accepts, Candidate, Probe};
use super::state::AppState;

/// The limits for a route that names none.
const DEFAULT_LIMITS: &[&str] = &["60 per minute", "10 per second"];

/// How a route is limited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// The default limits: 60 per minute and 10 per second.
    Default,
    /// No limit.
    Exempt,
    /// This limit only, such as `"300 per minute"`.
    Per(&'static str),
}

/// A layer on `route` that enforces `policy`, for the handlers and for the answer to a method
/// that has no handler. Python's endpoint is the scope of the counters, so each call of this
/// function opens a scope of its own.
///
/// # Panics
///
/// When `policy` is `Policy::Per` with a text that `_parse_limit` refuses. Python raises
/// `ValueError` where the decorator is applied, so a typo stops the start. Without the check the
/// route would run with no limit and nobody would see it.
pub fn limited<S>(route: MethodRouter<S>, policy: Policy) -> MethodRouter<S>
where
    S: Clone + Send + Sync + 'static,
{
    limited_if(route, policy, |_| true)
}

/// [`limited`] for a route whose pattern takes paths that Flask's rules do not. `accepts` says
/// which of the paths that the pattern took have a rule in Flask. The others are answered as
/// paths without a route, before any hook counts them.
pub fn limited_if<S>(route: MethodRouter<S>, policy: Policy, accepts: Accepts) -> MethodRouter<S>
where
    S: Clone + Send + Sync + 'static,
{
    if let Policy::Per(raw) = policy {
        assert!(
            parse(raw).is_some(),
            "unsupported rate limit expression: {raw:?}"
        );
    }
    static NEXT_SCOPE: AtomicU32 = AtomicU32::new(1);
    let scope = NEXT_SCOPE.fetch_add(1, Ordering::Relaxed);
    route.layer(axum::middleware::from_fn(
        move |params: Result<RawPathParams, RawPathParamsRejection>, req: Request, next: Next| {
            gate(policy, scope, accepts, params, req, next)
        },
    ))
}

#[derive(Debug, Clone, Copy)]
struct Spec {
    amount: u32,
    period: u64,
    raw: &'static str,
}

/// `_parse_limit`: `<amount> per <second|minute|hour>`, with the amount above zero.
fn parse(raw: &'static str) -> Option<Spec> {
    let lowered = raw.trim().to_lowercase();
    let parts: Vec<&str> = lowered.split_whitespace().collect();
    let [amount, per, period] = parts[..] else {
        return None;
    };
    if per != "per" {
        return None;
    }
    let amount: u32 = amount.parse().ok()?;
    let period = match period.trim_end_matches('s') {
        "second" => 1,
        "minute" => 60,
        "hour" => 3600,
        _ => return None,
    };
    (amount > 0).then_some(Spec {
        amount,
        period,
        raw,
    })
}

fn specs(policy: Policy) -> Vec<Spec> {
    match policy {
        Policy::Exempt => Vec::new(),
        Policy::Default => DEFAULT_LIMITS.iter().filter_map(|r| parse(r)).collect(),
        Policy::Per(raw) => parse(raw).into_iter().collect(),
    }
}

/// The verdict on one request. It rides on the response so that the header step can print it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub allowed: bool,
    pub limit: u32,
    pub remaining: u32,
    pub reset_at: u64,
    pub retry_after: u64,
}

impl Decision {
    /// `_is_more_limiting`: true when `self` is the one to report instead of `other`.
    pub fn more_limiting_than(&self, other: &Decision) -> bool {
        if self.allowed != other.allowed {
            return !self.allowed;
        }
        if !self.allowed {
            return self.reset_at > other.reset_at;
        }
        (self.remaining, self.reset_at) < (other.remaining, other.reset_at)
    }
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    window_start: u64,
    count: u32,
    period: u64,
}

type BucketKey = (u32, String, &'static str);

pub struct Limiter {
    buckets: Mutex<HashMap<BucketKey, Bucket>>,
}

impl Limiter {
    pub fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Count one request of `client` against the limits of `policy` in `scope`. `None` when no
    /// limit applies.
    pub fn check(&self, scope: u32, client: &str, policy: Policy, now: f64) -> Option<Decision> {
        let specs = specs(policy);
        if specs.is_empty() {
            return None;
        }
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        buckets.retain(|_, bucket| (bucket.window_start + bucket.period) as f64 > now);
        let mut best: Option<Decision> = None;
        for spec in specs {
            let window_start = (now / spec.period as f64).floor() as u64 * spec.period;
            let reset_at = window_start + spec.period;
            let key = (scope, client.to_owned(), spec.raw);
            let bucket = buckets.entry(key).or_insert(Bucket {
                window_start,
                count: 0,
                period: spec.period,
            });
            if bucket.window_start != window_start {
                bucket.window_start = window_start;
                bucket.count = 0;
            }
            bucket.count += 1;
            let count = bucket.count;
            let decision = Decision {
                allowed: count <= spec.amount,
                limit: spec.amount,
                remaining: spec.amount.saturating_sub(count),
                reset_at,
                retry_after: ((reset_at as f64 - now).ceil() as u64).max(1),
            };
            if best.as_ref().is_none_or(|b| decision.more_limiting_than(b)) {
                best = Some(decision);
            }
        }
        best
    }
}

impl Default for Limiter {
    fn default() -> Self {
        Self::new()
    }
}

/// The answer to a request over the limit: `jsonify({"error": "rate_limit_exceeded"}), 429`.
pub fn too_many_requests() -> Response {
    errors::json(
        StatusCode::TOO_MANY_REQUESTS,
        &json!({ "error": "rate_limit_exceeded" }),
    )
}

/// The layer of a route. A probe is answered here and goes no further. For a real request a named
/// limit counts, then the handler runs. The default limits were counted by the pipeline already.
async fn gate(
    policy: Policy,
    scope: u32,
    accepts: Accepts,
    params: Result<RawPathParams, RawPathParamsRejection>,
    req: Request,
    next: Next,
) -> Response {
    if let Some(asked) = req.extensions().get::<Probe>() {
        let captures: Vec<(&str, &str)> = params.iter().flat_map(RawPathParams::iter).collect();
        let candidate = Candidate::new(&asked.path, captures);
        return if accepts(&candidate) {
            probe::matched(policy, scope)
        } else {
            probe::not_matched()
        };
    }
    let Policy::Per(_) = policy else {
        return next.run(req).await;
    };
    let decision = match (
        req.extensions().get::<AppState>(),
        req.extensions().get::<RequestFacts>(),
    ) {
        (Some(state), Some(facts)) => state.limiter.check(
            scope,
            &facts.limiter_key,
            policy,
            state.clock.unix_seconds(),
        ),
        _ => None,
    };
    let mut response = match decision {
        Some(d) if !d.allowed => too_many_requests(),
        _ => next.run(req).await,
    };
    if let Some(d) = decision {
        response.extensions_mut().insert(d);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_parse_like_the_python_limiter() {
        let spec = parse("60 per minute").expect("valid");
        assert_eq!((spec.amount, spec.period), (60, 60));
        assert_eq!(parse(" 10 PER Seconds ").map(|s| s.period), Some(1));
        assert_eq!(parse("3 per hour").map(|s| s.period), Some(3600));
        assert!(parse("0 per minute").is_none());
        assert!(parse("10 every minute").is_none());
        assert!(parse("10 per day").is_none());
        assert!(parse("ten per minute").is_none());
        assert!(parse("10 per").is_none());
    }

    #[test]
    #[should_panic(expected = "unsupported rate limit expression")]
    fn a_route_with_a_limit_that_does_not_parse_stops_the_start() {
        let _ = limited::<()>(
            axum::routing::get(|| async {}),
            Policy::Per("30 each minute"),
        );
    }

    #[test]
    fn a_route_with_a_good_limit_is_built() {
        let _ = limited::<()>(
            axum::routing::get(|| async {}),
            Policy::Per("30 per minute"),
        );
    }

    #[test]
    fn the_default_limits_are_valid() {
        assert_eq!(specs(Policy::Default).len(), DEFAULT_LIMITS.len());
    }

    #[test]
    fn the_closest_limit_is_reported_and_a_window_resets() {
        let limiter = Limiter::new();
        let mut last = None;
        for _ in 0..11 {
            last = limiter.check(1, "10.0.0.1", Policy::Default, 1_000.5);
        }
        let denied = last.expect("limited");
        assert!(!denied.allowed);
        assert_eq!((denied.limit, denied.remaining), (10, 0));
        assert_eq!(denied.reset_at, 1_001);
        assert_eq!(denied.retry_after, 1);
        let next_second = limiter
            .check(1, "10.0.0.1", Policy::Default, 1_001.2)
            .expect("limited");
        assert!(next_second.allowed);
        assert_eq!((next_second.limit, next_second.remaining), (10, 9));
        let other_client = limiter
            .check(1, "10.0.0.2", Policy::Default, 1_000.6)
            .expect("limited");
        assert_eq!(other_client.remaining, 9);
        let other_scope = limiter
            .check(2, "10.0.0.1", Policy::Default, 1_000.6)
            .expect("limited");
        assert_eq!(other_scope.remaining, 9);
        assert!(limiter.check(1, "x", Policy::Exempt, 1.0).is_none());
    }

    #[test]
    fn a_refusal_beats_a_pass() {
        let pass = Decision {
            allowed: true,
            limit: 60,
            remaining: 0,
            reset_at: 10,
            retry_after: 1,
        };
        let refusal = Decision {
            allowed: false,
            limit: 10,
            remaining: 0,
            reset_at: 5,
            retry_after: 1,
        };
        assert!(refusal.more_limiting_than(&pass));
        assert!(!pass.more_limiting_than(&refusal));
        let later = Decision {
            reset_at: 9,
            ..refusal
        };
        assert!(later.more_limiting_than(&refusal));
    }
}
