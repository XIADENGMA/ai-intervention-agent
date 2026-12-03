//! The `defaults` of `POST /api/reset-feedback-config` are the fields of the `[feedback]` section.
//!
//! Locks `tests/test_reset_feedback_config_parity.py`. The route resets the whole section. It
//! once left out `backend_max_wait`, so a reset was partial. Python reads the keys of the
//! `defaults = {...}` literal with `ast` and compares them with the fields of the section model.
//! Rust builds the `defaults` in one function, so the test calls it. The model is the typed
//! `FeedbackConfig`, and the section view that a manager gives is checked too, because the route
//! writes into that view.
//!
//! The route itself, its body and its answer are locked by the scenarios
//! `notify_settings_feedback_reset` and `notify_settings_file_reset`.

use std::collections::BTreeSet;
use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::{ConfigManager, FeedbackConfig};
use ai_intervention_agent::web::notify_settings::feedback_defaults;
use serde_json::{Map, Value};

fn keys(map: &Map<String, Value>) -> BTreeSet<String> {
    map.keys().cloned().collect()
}

fn model_defaults() -> Map<String, Value> {
    match serde_json::to_value(FeedbackConfig::default()) {
        Ok(Value::Object(map)) => map,
        other => panic!("the section model is not an object: {other:?}"),
    }
}

/// `test_defaults_dict_keys_match_section_model_fields`
#[test]
fn the_keys_of_the_reset_match_the_fields_of_the_section_model() {
    let reset = keys(&feedback_defaults());
    assert!(
        !reset.is_empty(),
        "the defaults of the reset have no key at all"
    );

    let fields = keys(&model_defaults());

    assert_eq!(
        reset,
        fields,
        "missing in the reset, so it is silently not reset: {:?}; extra in the reset, a hidden \
         field: {:?}",
        fields.difference(&reset).collect::<Vec<_>>(),
        reset.difference(&fields).collect::<Vec<_>>()
    );
}

/// A reset puts back what a new section holds, key by key, so a default that moves in the model
/// moves in the reset.
#[test]
fn the_values_of_the_reset_are_the_defaults_of_the_section_model() {
    assert_eq!(feedback_defaults(), model_defaults());
}

/// The route writes into the section that a manager holds, so that view has the same fields.
#[test]
fn the_section_that_a_manager_holds_has_the_keys_of_the_reset() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("config.toml");
    let env = MapEnv::default();
    let ctx = PathContext {
        platform: Platform::current(),
        env: &env,
        cwd: std::env::current_dir().ok(),
        exe: std::env::current_exe().ok(),
    };
    let manager = ConfigManager::open_in(
        &path.to_string_lossy(),
        &ctx,
        Arc::new(ManualClock::new(1_800_000_000.0)),
        Arc::new(ManualTimers::new()),
    );

    let section = keys(&manager.get_section("feedback"));

    assert_eq!(section, keys(&feedback_defaults()));
    manager.shutdown();
}
