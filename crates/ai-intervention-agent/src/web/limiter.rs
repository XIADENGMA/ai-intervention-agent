//! A fixed-window rate limiter, per client and per route.
//!
//! A route picks a [`Policy`]. A request passes only when every limit that applies to it passes.
//! The reply reports the limit that is closest to running out: a refusal beats a pass, of two
//! refusals the one that lifts later, of two passes the one with fewer calls left.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::MethodRouter;

use super::headers::ClientIp;
use super::state::AppState;

/// The limits for a route that names none.
const DEFAULT_LIMITS: &[&str] = &["60 per minute", "10 per second"];

/// How a route is limited.
#[derive(Debug, Clone, Copy)]
pub enum Policy {
    /// The default limits: 60 per minute and 10 per second.
    Default,
    /// No limit.
    Exempt,
    /// This limit only, such as `"300 per minute"`.
    Per(&'static str),
}

/// A route-level layer on `route` that enforces `policy`.
pub fn limited<S>(route: MethodRouter<S>, policy: Policy) -> MethodRouter<S>
where
    S: Clone + Send + Sync + 'static,
{
    route.route_layer(axum::middleware::from_fn(
        move |req: Request, next: Next| enforce(policy, req, next),
    ))
}

#[derive(Debug, Clone, Copy)]
struct Spec {
    amount: u32,
    period: u64,
    raw: &'static str,
}

fn parse(raw: &'static str) -> Option<Spec> {
    let mut parts = raw.split_whitespace();
    let amount: u32 = parts.next()?.parse().ok()?;
    if parts.next()? != "per" {
        return None;
    }
    let period = match parts.next()?.trim_end_matches('s') {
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

/// The verdict on one request. It rides on the response so the header layer can print it.
#[derive(Debug, Clone, Copy)]
pub struct Decision {
    pub allowed: bool,
    pub limit: u32,
    pub remaining: u32,
    pub reset_at: u64,
    pub retry_after: u64,
}

impl Decision {
    /// True when `self` is the one to report instead of `other`.
    fn more_limiting_than(&self, other: &Decision) -> bool {
        if self.allowed != other.allowed {
            return !self.allowed;
        }
        if !self.allowed {
            return self.reset_at > other.reset_at;
        }
        (self.remaining, self.reset_at) < (other.remaining, other.reset_at)
    }
}

type BucketKey = (String, IpAddr, &'static str);

pub struct Limiter {
    buckets: Mutex<HashMap<BucketKey, (u64, u32)>>,
}

impl Limiter {
    pub fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
        }
    }

    fn check(&self, scope: &str, client: IpAddr, specs: &[Spec], now: f64) -> Option<Decision> {
        if specs.is_empty() {
            return None;
        }
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        buckets.retain(|(_, _, raw), (window, _)| {
            let period = parse(raw).map_or(1, |s| s.period);
            (*window + period) as f64 > now
        });
        let mut best: Option<Decision> = None;
        for spec in specs {
            let window_start = (now / spec.period as f64).floor() as u64 * spec.period;
            let reset_at = window_start + spec.period;
            let key = (scope.to_owned(), client, spec.raw);
            let entry = buckets.entry(key).or_insert((window_start, 0));
            if entry.0 != window_start {
                *entry = (window_start, 0);
            }
            entry.1 += 1;
            let count = entry.1;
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

async fn enforce(policy: Policy, req: Request, next: Next) -> Response {
    let specs: Vec<Spec> = match policy {
        Policy::Exempt => Vec::new(),
        Policy::Default => DEFAULT_LIMITS.iter().filter_map(|r| parse(r)).collect(),
        Policy::Per(raw) => parse(raw).into_iter().collect(),
    };
    let decision = match (
        req.extensions().get::<AppState>(),
        req.extensions().get::<ClientIp>(),
    ) {
        (Some(state), Some(client)) => {
            let scope = format!(
                "{} {}",
                req.method(),
                req.extensions()
                    .get::<axum::extract::MatchedPath>()
                    .map_or(req.uri().path(), |m| m.as_str())
            );
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64());
            state.limiter.check(&scope, client.0, &specs, now)
        }
        _ => None,
    };
    let mut response = match decision {
        Some(d) if !d.allowed => (
            StatusCode::TOO_MANY_REQUESTS,
            axum::Json(serde_json::json!({ "error": "rate_limit_exceeded" })),
        )
            .into_response(),
        _ => next.run(req).await,
    };
    if let Some(d) = decision {
        response.extensions_mut().insert(d);
    }
    response
}
