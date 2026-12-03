//! The rules of the token wall: who must show a token, and how.
//!
//! Port of `web_ui_auth.py`. A Web UI that listens only on this computer needs no token. One
//! that listens beyond it answers every client that is not on this computer with `401` until the
//! client shows `network_security.api_token`, in a header or in the session cookie that
//! `POST /api/session` sets. This module holds the rules without HTTP: the public paths, the token
//! and cookie comparison, and the count of wrong tokens. The wall itself is in the `guard`
//! module, and the sign-in route is in `routes/auth.rs`.
//!
//! Header values are the latin-1 text of the bytes that the client sent, as WSGI hands them over.
//! A JSON string is real text. [`token_matches`] and [`typed_token_matches`] differ for that
//! reason.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::clock::Clock;
use crate::pycompat;

/// The header that carries the token. `Authorization: Bearer` works too.
pub const TOKEN_HEADER: &str = "X-API-Token";

/// The route that turns a token into a session cookie.
pub const SIGN_IN_PATH: &str = "/api/session";

pub const SESSION_COOKIE_PREFIX: &str = "aiia_session";

/// How long a browser keeps the session cookie.
pub const SESSION_SECONDS: u64 = 30 * 24 * 60 * 60;

/// A shorter token counts as not set. The configuration check applies the same limit.
pub const MIN_TOKEN_LENGTH: usize = 16;

/// The longest token that the configuration keeps. A longer text is cut.
pub const MAX_TOKEN_LENGTH: usize = 256;

/// A client that shows a wrong token this many times within [`FAILURE_WINDOW_SECONDS`] must wait.
pub const MAX_FAILURES: usize = 10;
pub const FAILURE_WINDOW_SECONDS: f64 = 60.0;

/// How many client addresses the table of wrong tokens keeps.
pub const MAX_TRACKED_CLIENTS: usize = 1024;

pub const PUBLIC_PATH_PREFIXES: [&str; 7] = [
    "/static/css/",
    "/static/js/",
    "/static/locales/",
    "/static/lottie/",
    "/fonts/",
    "/icons/",
    "/sounds/",
];

pub const PUBLIC_PATHS: [&str; 7] = [
    // Files that every installation serves in the same way.
    "/favicon.ico",
    "/manifest.webmanifest",
    "/offline.html",
    "/notification-service-worker.js",
    // The MCP server and monitors ask these two before they have any token.
    "/api/health",
    "/api/system/health",
    // The route that checks a token cannot ask for one.
    SIGN_IN_PATH,
];

/// The text that the session cookie is a keyed hash of.
const SESSION_MESSAGE: &[u8] = b"ai-intervention-agent web session v1";

/// The name of the session cookie of the Web UI that listens on `port`.
///
/// A browser keeps cookies by host name and not by port. Two Web UIs on one host that have
/// different tokens would overwrite each other's cookie if both used one name.
pub fn session_cookie_name(port: u16) -> String {
    format!("{SESSION_COOKIE_PREFIX}_{port}")
}

/// Does the token wall let this path through without a token?
pub fn is_public_path(path: &str) -> bool {
    PUBLIC_PATHS.contains(&path)
        || PUBLIC_PATH_PREFIXES
            .iter()
            .any(|prefix| path.starts_with(prefix))
}

/// The token in the request headers, or `""`. `Authorization: Bearer <token>` comes first, then
/// `X-API-Token`. Both arguments are the joined header values, as Flask's `headers.get` gives them.
pub fn extract_presented_token(authorization: Option<&str>, token_header: Option<&str>) -> String {
    let auth = pycompat::strip(authorization.unwrap_or(""));
    let mut chars = auth.chars();
    let lead: String = chars.by_ref().take(7).collect();
    if lead.eq_ignore_ascii_case("bearer ") {
        return pycompat::strip(chars.as_str()).to_owned();
    }
    pycompat::strip(token_header.unwrap_or("")).to_owned()
}

/// What the configuration keeps of `network_security.api_token`: white space and control
/// characters are cut out, a text under 16 characters counts as not set, a text over 256
/// characters is cut. Port of `_clean_api_token` for a string value.
pub fn clean_api_token(raw: &str) -> String {
    let stripped = pycompat::strip(raw);
    let mut cleaned: String = if stripped
        .chars()
        .any(|c| pycompat::is_space(c) || u32::from(c) < 0x20)
    {
        stripped
            .chars()
            .filter(|c| !(pycompat::is_space(*c) || u32::from(*c) < 0x20))
            .collect()
    } else {
        stripped.to_owned()
    };
    if !cleaned.is_empty() && cleaned.chars().count() < MIN_TOKEN_LENGTH {
        cleaned.clear();
    }
    if cleaned.chars().count() > MAX_TOKEN_LENGTH {
        cleaned = cleaned.chars().take(MAX_TOKEN_LENGTH).collect();
    }
    cleaned
}

/// Compare in constant time. A token that is not set (or is too short) matches nothing.
fn same_bytes(configured: &str, presented: &[u8]) -> bool {
    if configured.is_empty()
        || configured.chars().count() < MIN_TOKEN_LENGTH
        || presented.is_empty()
    {
        return false;
    }
    configured.as_bytes().ct_eq(presented).into()
}

/// Is `presented`, a header value, the configured token? The time does not depend on the input.
///
/// WSGI hands a header value over as latin-1 text, so encoding it as latin-1 gives back the
/// bytes that the client sent. A value outside latin-1 cannot come from a real server and
/// matches nothing.
pub fn token_matches(configured: &str, presented: &str) -> bool {
    let mut bytes = Vec::with_capacity(presented.len());
    for c in presented.chars() {
        let Ok(byte) = u8::try_from(u32::from(c)) else {
            return false;
        };
        bytes.push(byte);
    }
    same_bytes(configured, &bytes)
}

/// Is `typed`, text from a JSON body, the configured token? A JSON string is real text, so its
/// bytes are its UTF-8 encoding, as for the configured token.
pub fn typed_token_matches(configured: &str, typed: &str) -> bool {
    same_bytes(configured, pycompat::strip(typed).as_bytes())
}

/// The cookie value for `token`: a keyed hash of a fixed text, not the token itself.
///
/// The same token always gives the same value, so a sign-in survives a restart of the Web UI.
/// A new token gives a new value, so rotating the token signs every browser out.
pub fn session_cookie_value(token: &str) -> String {
    // HMAC accepts a key of any length. `new_from_slice` cannot fail for it.
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(token.as_bytes())
        .expect("HMAC takes a key of any length");
    mac.update(SESSION_MESSAGE);
    let digest = mac.finalize().into_bytes();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Is `cookie` the session cookie that `token` gives?
pub fn session_cookie_matches(token: &str, cookie: &str) -> bool {
    if token.is_empty() || token.chars().count() < MIN_TOKEN_LENGTH || cookie.is_empty() {
        return false;
    }
    session_cookie_value(token)
        .as_bytes()
        .ct_eq(cookie.as_bytes())
        .into()
}

/// Does the token header or the session cookie of a request match the configured token?
///
/// `header_token` is what [`extract_presented_token`] found (`""` for none) and `cookie` is the
/// value of the session cookie (`""` for none). One of the two must match.
pub fn credentials_match(configured: &str, header_token: &str, cookie: &str) -> bool {
    if !header_token.is_empty() && token_matches(configured, header_token) {
        return true;
    }
    session_cookie_matches(configured, cookie)
}

/// Counts the wrong tokens of each client address and says who must wait.
///
/// A client address that shows `max_failures` wrong tokens within the window gets a wait until its
/// oldest wrong token is one window old. A right token clears the count. The table keeps at most
/// `max_tracked` addresses.
pub struct SignInFailures {
    max_failures: usize,
    window_seconds: f64,
    max_tracked: usize,
    clock: Arc<dyn Clock>,
    /// In the order in which the clients first failed, so the oldest is first.
    failures: Mutex<Vec<(String, VecDeque<f64>)>>,
}

impl SignInFailures {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self::with_limits(
            MAX_FAILURES,
            FAILURE_WINDOW_SECONDS,
            MAX_TRACKED_CLIENTS,
            clock,
        )
    }

    pub fn with_limits(
        max_failures: usize,
        window_seconds: f64,
        max_tracked: usize,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            max_failures,
            window_seconds,
            max_tracked,
            clock,
            failures: Mutex::new(Vec::new()),
        }
    }

    fn table(&self) -> std::sync::MutexGuard<'_, Vec<(String, VecDeque<f64>)>> {
        self.failures.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Seconds that `client` must wait before it may try again. `0.0` means it may try now.
    pub fn wait_seconds(&self, client: &str) -> f64 {
        let mut table = self.table();
        let Some(index) = self.recent(&mut table, client) else {
            return 0.0;
        };
        let recent = &table[index].1;
        if recent.len() < self.max_failures {
            return 0.0;
        }
        let oldest = recent.front().copied().unwrap_or(0.0);
        (oldest + self.window_seconds - self.clock.monotonic_seconds()).max(0.0)
    }

    /// Count one wrong token for `client`.
    pub fn record_failure(&self, client: &str) {
        let mut table = self.table();
        let index = match self.recent(&mut table, client) {
            Some(index) => index,
            None => {
                self.make_room(&mut table);
                table.push((client.to_owned(), VecDeque::new()));
                table.len() - 1
            }
        };
        let now = self.clock.monotonic_seconds();
        table[index].1.push_back(now);
    }

    /// Forget the wrong tokens of `client`: it showed a right one.
    pub fn clear(&self, client: &str) {
        self.table().retain(|(name, _)| name != client);
    }

    /// The position of `client` in the table after its expired wrong tokens went. `None` when it
    /// has none left (the entry is removed then).
    fn recent(&self, table: &mut Vec<(String, VecDeque<f64>)>, client: &str) -> Option<usize> {
        let index = table.iter().position(|(name, _)| name == client)?;
        let oldest_kept = self.clock.monotonic_seconds() - self.window_seconds;
        let recent = &mut table[index].1;
        while recent.front().is_some_and(|&at| at <= oldest_kept) {
            recent.pop_front();
        }
        if recent.is_empty() {
            table.remove(index);
            return None;
        }
        Some(index)
    }

    /// Keep the table small: drop clients whose wrong tokens all expired, then the oldest.
    fn make_room(&self, table: &mut Vec<(String, VecDeque<f64>)>) {
        if table.len() < self.max_tracked {
            return;
        }
        let names: Vec<String> = table.iter().map(|(name, _)| name.clone()).collect();
        for name in names {
            self.recent(table, &name);
        }
        while table.len() >= self.max_tracked && !table.is_empty() {
            table.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn failures(max: usize, window: f64, tracked: usize) -> (SignInFailures, Arc<ManualClock>) {
        let clock = Arc::new(ManualClock::new(1_000.0));
        (
            SignInFailures::with_limits(max, window, tracked, clock.clone()),
            clock,
        )
    }

    #[test]
    fn bearer_wins_over_the_token_header() {
        assert_eq!(
            extract_presented_token(Some("Bearer abc"), Some("zzz")),
            "abc"
        );
        assert_eq!(extract_presented_token(Some(" bEaReR  abc "), None), "abc");
        assert_eq!(
            extract_presented_token(Some("Basic abc"), Some(" zzz ")),
            "zzz"
        );
        assert_eq!(extract_presented_token(Some("Bearer"), Some("zzz")), "zzz");
        assert_eq!(extract_presented_token(None, None), "");
    }

    #[test]
    fn short_and_missing_tokens_match_nothing() {
        assert!(token_matches(TOKEN, TOKEN));
        assert!(!token_matches("", ""));
        assert!(!token_matches("short", "short"));
        assert!(!token_matches(TOKEN, "\u{20ac}"));
        assert!(typed_token_matches(TOKEN, &format!("  {TOKEN}\n")));
        assert!(!typed_token_matches(TOKEN, ""));
    }

    #[test]
    fn the_cookie_is_a_keyed_hash_of_the_token() {
        let value = session_cookie_value(TOKEN);
        assert_eq!(value.len(), 64);
        assert_ne!(value, TOKEN);
        assert!(session_cookie_matches(TOKEN, &value));
        assert!(!session_cookie_matches(TOKEN, &value.to_uppercase()));
        assert!(!session_cookie_matches("", &value));
        assert!(credentials_match(TOKEN, "", &value));
        assert!(credentials_match(TOKEN, TOKEN, ""));
        assert!(!credentials_match(TOKEN, "nope", "also nope"));
    }

    #[test]
    fn public_paths_are_exact_or_under_a_prefix() {
        assert!(is_public_path("/api/health"));
        assert!(is_public_path("/api/session"));
        assert!(is_public_path("/static/js/code-highlight.js"));
        assert!(!is_public_path("/api/health/"));
        assert!(!is_public_path("/static/js"));
        assert!(!is_public_path("/api/tasks"));
    }

    #[test]
    fn the_token_is_cleaned_like_the_config_does() {
        assert_eq!(clean_api_token(" abc "), "");
        assert_eq!(clean_api_token(&format!(" {TOKEN} ")), TOKEN);
        assert_eq!(
            clean_api_token("0123456789 abcdef 0123456789"),
            "0123456789abcdef0123456789"
        );
        assert_eq!(clean_api_token(&"x".repeat(300)).chars().count(), 256);
    }

    #[test]
    fn ten_wrong_tokens_in_a_minute_make_a_client_wait() {
        let (table, clock) = failures(3, 60.0, 8);
        assert_eq!(table.wait_seconds("a"), 0.0);
        for _ in 0..3 {
            table.record_failure("a");
            clock.advance(1.0);
        }
        assert_eq!(table.wait_seconds("a"), 57.0);
        assert_eq!(table.wait_seconds("b"), 0.0);
        clock.advance(57.0);
        assert_eq!(table.wait_seconds("a"), 0.0);
    }

    #[test]
    fn a_right_token_clears_the_count() {
        let (table, _) = failures(2, 60.0, 8);
        table.record_failure("a");
        table.record_failure("a");
        assert!(table.wait_seconds("a") > 0.0);
        table.clear("a");
        assert_eq!(table.wait_seconds("a"), 0.0);
    }

    #[test]
    fn the_table_drops_the_oldest_client_when_it_is_full() {
        let (table, _) = failures(1, 60.0, 2);
        table.record_failure("a");
        table.record_failure("b");
        table.record_failure("c");
        assert_eq!(table.wait_seconds("a"), 0.0);
        assert!(table.wait_seconds("b") > 0.0);
        assert!(table.wait_seconds("c") > 0.0);
    }
}
