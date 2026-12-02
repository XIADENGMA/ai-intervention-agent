//! The key value store that the page rules read and write.
//!
//! The browser owns `localStorage`. The foundation wraps it and implements this trait, and the
//! tests implement it over a map. The rules of the page need three calls only, and each call may
//! fail: there may be no storage, the quota may be full, or a privacy setting may refuse access.
//! The old code catches every such failure, so the rules here take an `Err` as "not available".

/// A storage call failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("storage call failed: {0}")]
pub struct StorageError(pub String);

/// The three `localStorage` calls that the page rules make.
pub trait Storage {
    /// `getItem`: the stored text, or `None` when the key is not there.
    fn get_item(&self, key: &str) -> Result<Option<String>, StorageError>;
    /// `setItem`.
    fn set_item(&mut self, key: &str, value: &str) -> Result<(), StorageError>;
    /// `removeItem`.
    fn remove_item(&mut self, key: &str) -> Result<(), StorageError>;
}

/// The probe that every store runs before it writes: set a key, then remove it. Storage that
/// fails either call counts as not available. `probe_key` is the name that the old file used.
pub fn is_available<S: Storage>(storage: &mut S, probe_key: &str) -> bool {
    storage.set_item(probe_key, "1").is_ok() && storage.remove_item(probe_key).is_ok()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Default)]
    struct Map {
        items: BTreeMap<String, String>,
        fail_set: bool,
        fail_remove: bool,
    }

    impl Storage for Map {
        fn get_item(&self, key: &str) -> Result<Option<String>, StorageError> {
            Ok(self.items.get(key).cloned())
        }

        fn set_item(&mut self, key: &str, value: &str) -> Result<(), StorageError> {
            if self.fail_set {
                return Err(StorageError("quota".into()));
            }
            self.items.insert(key.to_owned(), value.to_owned());
            Ok(())
        }

        fn remove_item(&mut self, key: &str) -> Result<(), StorageError> {
            if self.fail_remove {
                return Err(StorageError("remove".into()));
            }
            self.items.remove(key);
            Ok(())
        }
    }

    #[test]
    fn the_probe_leaves_nothing_behind() {
        let mut storage = Map::default();
        assert!(is_available(&mut storage, "probe"));
        assert!(storage.items.is_empty());
    }

    #[test]
    fn a_failed_set_or_remove_means_not_available() {
        let mut storage = Map {
            fail_set: true,
            ..Map::default()
        };
        assert!(!is_available(&mut storage, "probe"));
        let mut storage = Map {
            fail_remove: true,
            ..Map::default()
        };
        assert!(!is_available(&mut storage, "probe"));
        // The probe key stays when only the remove fails, as in the old code.
        assert_eq!(storage.items.get("probe").map(String::as_str), Some("1"));
    }
}
