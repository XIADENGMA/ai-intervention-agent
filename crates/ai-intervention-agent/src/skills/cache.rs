//! The catalog is kept for a short time. The picker asks for it each time the user types `/`, and
//! a scan reads the disk.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;

use super::roots::resolve_skill_roots;
use super::scan::scan_roots;
use super::{Catalog, Kind, MAX_ENTRIES, SCAN_BUDGET_SECONDS};

/// The one slot of the catalog cache (`_cache_key`, `_cache_value`, `_cache_stamp`).
///
/// The key is the list of resolved roots, so a changed setting, or a directory that appears or
/// goes, gives a fresh scan. Python keeps the slot in module globals. Here the web state owns
/// it, and each test has its own.
#[derive(Default)]
pub struct SkillCache {
    slot: Mutex<Option<Cached>>,
}

struct Cached {
    key: Vec<(String, Kind)>,
    catalog: Arc<Catalog>,
    stamp: f64,
}

impl SkillCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// `invalidate_cache`: forget the catalog.
    pub fn invalidate(&self) {
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// The catalog for a `skill_dirs` setting, kept for `ttl` seconds (`get_catalog`).
    ///
    /// A hit needs the same roots and an age from zero up to `ttl`, so a clock that went back
    /// is a miss. The lock is held during the scan, so two callers that arrive together scan
    /// once. The stamp is taken after the scan, which makes the age count from its end.
    pub fn get_catalog(
        &self,
        configured: &Value,
        home: Option<&Path>,
        cwd: Option<&Path>,
        ttl: f64,
        clock: &dyn Fn() -> f64,
    ) -> Arc<Catalog> {
        let roots = resolve_skill_roots(configured, home, cwd);
        let key: Vec<(String, Kind)> = roots
            .iter()
            .map(|root| (root.path.to_string_lossy().into_owned(), root.kind))
            .collect();
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        let now = clock();
        if let Some(cached) = slot.as_ref() {
            let age = now - cached.stamp;
            if cached.key == key && (0.0..ttl).contains(&age) {
                return Arc::clone(&cached.catalog);
            }
        }
        let catalog = Arc::new(scan_roots(&roots, MAX_ENTRIES, SCAN_BUDGET_SECONDS, clock));
        *slot = Some(Cached {
            key,
            catalog: Arc::clone(&catalog),
            stamp: clock(),
        });
        catalog
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use serde_json::json;

    use super::*;
    use crate::skills::CACHE_TTL_SECONDS;

    fn write_skill(base: &Path, name: &str) {
        let dir = base.join(name);
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: d\n---\n"),
        )
        .expect("write");
    }

    fn names(catalog: &Catalog) -> Vec<String> {
        catalog
            .skills
            .iter()
            .map(|entry| entry.name.clone())
            .collect()
    }

    #[test]
    fn a_catalog_is_reused_until_it_is_older_than_the_ttl() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        write_skill(base, "one");
        let configured = json!([base.to_string_lossy()]);
        let now = Cell::new(100.0_f64);
        let clock = || now.get();
        let cache = SkillCache::new();
        let get = || cache.get_catalog(&configured, None, None, CACHE_TTL_SECONDS, &clock);

        assert_eq!(names(&get()), ["one"]);
        write_skill(base, "two");
        now.set(129.0);
        assert_eq!(names(&get()), ["one"], "younger than the ttl is a hit");
        now.set(130.0);
        assert_eq!(names(&get()), ["one", "two"], "exactly the ttl is a miss");
        write_skill(base, "three");
        now.set(100.0);
        assert_eq!(
            names(&get()),
            ["one", "three", "two"],
            "a clock that went back is a miss"
        );
    }

    #[test]
    fn another_setting_is_a_miss_and_invalidate_forgets_the_slot() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path();
        write_skill(&base.join("a"), "one");
        write_skill(&base.join("b"), "two");
        let clock = || 0.0;
        let cache = SkillCache::new();
        let ask = |sub: &str| {
            let configured = json!([base.join(sub).to_string_lossy()]);
            names(&cache.get_catalog(&configured, None, None, CACHE_TTL_SECONDS, &clock))
        };
        assert_eq!(ask("a"), ["one"]);
        assert_eq!(ask("b"), ["two"]);
        write_skill(&base.join("b"), "three");
        assert_eq!(ask("b"), ["two"]);
        cache.invalidate();
        assert_eq!(ask("b"), ["three", "two"]);
    }
}
