//! `localStorage` and `sessionStorage`, with the tolerance that the page script has.
//!
//! A browser may throw on any access: `SecurityError` when storage is blocked, and
//! `QuotaExceededError` on a write. The JavaScript wraps each call in `try` and carries on. The
//! [`Store`] methods do the same: a read that fails is a miss and a write that fails returns
//! `false`.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use web_sys::Storage;

use crate::dom;

pub trait Store {
    fn get(&self, key: &str) -> Option<String>;
    /// `false` when the browser refused the write, for example because the quota is full.
    fn set(&self, key: &str, value: &str) -> bool;
    /// `false` when the browser refused the call. Removing a key that is not there succeeds.
    fn remove(&self, key: &str) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Area {
    Local,
    Session,
}

/// `window.localStorage` or `window.sessionStorage`, looked up on each call because the lookup
/// itself is what throws.
#[derive(Debug, Clone, Copy)]
pub struct WebStore {
    area: Area,
}

impl WebStore {
    pub fn local() -> Self {
        Self { area: Area::Local }
    }

    pub fn session() -> Self {
        Self {
            area: Area::Session,
        }
    }

    fn storage(&self) -> Option<Storage> {
        let window = dom::window().ok()?;
        match self.area {
            Area::Local => window.local_storage(),
            Area::Session => window.session_storage(),
        }
        .ok()?
    }
}

impl Store for WebStore {
    fn get(&self, key: &str) -> Option<String> {
        self.storage()?.get_item(key).ok()?
    }

    fn set(&self, key: &str, value: &str) -> bool {
        self.storage()
            .is_some_and(|storage| storage.set_item(key, value).is_ok())
    }

    fn remove(&self, key: &str) -> bool {
        self.storage()
            .is_some_and(|storage| storage.remove_item(key).is_ok())
    }
}

/// A store in memory, for tests. It can play a browser that has no storage or a full one.
#[derive(Debug, Default)]
pub struct MemoryStore {
    items: RefCell<BTreeMap<String, String>>,
    blocked: Cell<bool>,
    full: Cell<bool>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every call fails, as when the browser blocks storage for the page.
    pub fn blocked() -> Self {
        let store = Self::default();
        store.blocked.set(true);
        store
    }

    /// Reads work and writes fail, as when the quota is used up.
    pub fn set_full(&self, full: bool) {
        self.full.set(full);
    }

    pub fn len(&self) -> usize {
        self.items.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.borrow().is_empty()
    }
}

impl Store for MemoryStore {
    fn get(&self, key: &str) -> Option<String> {
        if self.blocked.get() {
            return None;
        }
        self.items.borrow().get(key).cloned()
    }

    fn set(&self, key: &str, value: &str) -> bool {
        if self.blocked.get() || self.full.get() {
            return false;
        }
        self.items
            .borrow_mut()
            .insert(key.to_owned(), value.to_owned());
        true
    }

    fn remove(&self, key: &str) -> bool {
        if self.blocked.get() {
            return false;
        }
        self.items.borrow_mut().remove(key);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_comes_back_and_a_removed_key_is_gone() {
        let store = MemoryStore::new();
        assert!(store.set("k", "v"));
        assert_eq!(store.get("k").as_deref(), Some("v"));
        assert!(store.remove("k"));
        assert_eq!(store.get("k"), None);
        assert!(store.remove("k"), "removing a missing key is not a failure");
    }

    #[test]
    fn a_blocked_store_misses_every_read_and_refuses_every_write() {
        let store = MemoryStore::blocked();
        assert!(!store.set("k", "v"));
        assert_eq!(store.get("k"), None);
        assert!(!store.remove("k"));
        assert!(store.is_empty());
    }

    #[test]
    fn a_full_store_still_reads_what_it_has() {
        let store = MemoryStore::new();
        assert!(store.set("a", "1"));
        store.set_full(true);
        assert!(!store.set("b", "2"));
        assert_eq!(store.get("a").as_deref(), Some("1"));
        assert_eq!(store.get("b"), None);
        store.set_full(false);
        assert!(store.set("b", "2"));
        assert_eq!(store.len(), 2);
    }
}
