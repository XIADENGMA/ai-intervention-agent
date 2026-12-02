//! The object URLs of the previews: port of the registry in `image-upload.js`.
//!
//! The page makes an object URL for each preview and for the pictures it shrinks. A URL holds the
//! file in memory until it is revoked, so the page revokes it when the picture goes, and an
//! interval revokes what nobody holds any more: a URL that is 20 minutes old and that no picture
//! of the composer or of a parked task shows.
//!
//! [`UrlRegistry`] keeps the two lists of the old code (the set of URLs and the map of creation
//! times, both in order of insertion) and the id of the interval. Everything that touches the
//! browser goes through [`UrlHost`]. The registry calls it in the order in which the old code
//! made the same calls, and the replay checks that order.

use std::collections::BTreeSet;

/// `OBJECT_URL_MAX_AGE_MS`: 20 minutes.
pub const OBJECT_URL_MAX_AGE_MS: f64 = 20.0 * 60.0 * 1000.0;

/// `OBJECT_URL_CLEANUP_INTERVAL_MS`: 5 minutes.
pub const OBJECT_URL_CLEANUP_INTERVAL_MS: u64 = 5 * 60 * 1000;

/// What the registry asks of the page.
pub trait UrlHost {
    /// `URL.revokeObjectURL(url)`. An error is a throw. The old code then keeps the URL.
    fn revoke_object_url(&mut self, url: &str) -> Result<(), String>;
    /// `typeof setInterval === "function"`.
    fn can_set_interval(&self) -> bool;
    /// `document.hidden === true`.
    fn document_hidden(&self) -> bool;
    /// `setInterval(callback, every_ms)`. The page calls [`UrlRegistry::cleanup_expired`] at each
    /// tick. The result is the id of the interval.
    fn set_interval(&mut self, every_ms: u64) -> u64;
    /// `clearInterval(id)`.
    fn clear_interval(&mut self, id: u64);
    /// `_previewUrlsInUse`: the preview URLs of the pictures of the composer and of every parked
    /// task. The registry asks once for each cleanup, and only when a URL is old enough.
    fn urls_in_use(&mut self) -> BTreeSet<String>;
}

/// The URLs that the page holds, when each was made, and the interval that cleans them up.
#[derive(Debug, Default)]
pub struct UrlRegistry {
    urls: Vec<String>,
    times: Vec<(String, f64)>,
    interval: Option<u64>,
}

impl UrlRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// The URLs, in the order in which they were made (`objectURLs`).
    pub fn tracked(&self) -> &[String] {
        &self.urls
    }

    /// The creation time of each URL (`urlCreationTime`).
    pub fn creation_times(&self) -> &[(String, f64)] {
        &self.times
    }

    /// The id of the interval, if one runs.
    pub fn interval(&self) -> Option<u64> {
        self.interval
    }

    /// The end of `createObjectURL`, after `URL.createObjectURL` gave `url` at time `now`. A URL
    /// that is known keeps its place in both lists and takes the new time.
    pub fn track(&mut self, url: &str, now: f64, host: &mut dyn UrlHost) {
        if !self.urls.iter().any(|have| have == url) {
            self.urls.push(url.to_owned());
        }
        match self.times.iter_mut().find(|(have, _)| have == url) {
            Some(entry) => entry.1 = now,
            None => self.times.push((url.to_owned(), now)),
        }
        self.start_periodic(host);
    }

    /// `revokeObjectURL`. An empty or unknown URL does nothing. A revoke that fails keeps the URL.
    /// Returns whether the URL was revoked.
    pub fn revoke(&mut self, url: &str, host: &mut dyn UrlHost) -> bool {
        if url.is_empty() || !self.urls.iter().any(|have| have == url) {
            return false;
        }
        if host.revoke_object_url(url).is_err() {
            return false;
        }
        self.urls.retain(|have| have != url);
        self.times.retain(|(have, _)| have != url);
        self.stop_if_idle(host);
        true
    }

    /// `cleanupAllObjectURLs`: every URL is revoked, and a revoke that fails is skipped. Returns
    /// the number of URLs that it held.
    pub fn cleanup_all(&mut self, host: &mut dyn UrlHost) -> usize {
        let count = self.urls.len();
        for url in &self.urls {
            // The old code logs the failure and goes on.
            let _ = host.revoke_object_url(url);
        }
        self.urls.clear();
        self.times.clear();
        self.stop_periodic(host);
        count
    }

    /// `cleanupExpiredObjectURLs(now)`: revokes each URL that is over 20 minutes old and that no
    /// picture shows. Returns how many it revoked.
    pub fn cleanup_expired(&mut self, now: f64, host: &mut dyn UrlHost) -> usize {
        let mut expired = Vec::new();
        let mut in_use: Option<BTreeSet<String>> = None;
        for (url, created) in &self.times {
            if now - created > OBJECT_URL_MAX_AGE_MS {
                let used = in_use.get_or_insert_with(|| host.urls_in_use());
                if !used.contains(url) {
                    expired.push(url.clone());
                }
            }
        }
        for url in &expired {
            self.revoke(url, host);
        }
        self.stop_if_idle(host);
        expired.len()
    }

    /// `startPeriodicCleanup`: the id of the interval that runs, or that starts now. None when
    /// the page cannot run one, holds no URL, or is hidden.
    pub fn start_periodic(&mut self, host: &mut dyn UrlHost) -> Option<u64> {
        if let Some(id) = self.interval {
            return Some(id);
        }
        if !(host.can_set_interval() && !self.urls.is_empty() && !host.document_hidden()) {
            return None;
        }
        let id = host.set_interval(OBJECT_URL_CLEANUP_INTERVAL_MS);
        self.interval = Some(id);
        Some(id)
    }

    /// `stopPeriodicCleanup`. Returns whether an interval was running.
    pub fn stop_periodic(&mut self, host: &mut dyn UrlHost) -> bool {
        match self.interval.take() {
            Some(id) => {
                host.clear_interval(id);
                true
            }
            None => false,
        }
    }

    /// `syncObjectURLCleanupWithVisibility`, for the events `visibilitychange` and `pageshow`: a
    /// hidden page stops the interval, and a visible one cleans up and starts it again.
    pub fn sync_visibility(&mut self, now: f64, host: &mut dyn UrlHost) {
        if host.document_hidden() {
            self.stop_periodic(host);
            return;
        }
        self.cleanup_expired(now, host);
        self.start_periodic(host);
    }

    fn stop_if_idle(&mut self, host: &mut dyn UrlHost) {
        if self.urls.is_empty() {
            self.stop_periodic(host);
        }
    }
}
