//! What a route that changes the config tells the page about the file, and how it reads a
//! section. Port of `web_ui_routes/_config_persistence.py`.
//!
//! A `config.toml` with a broken line cannot be parsed. The server goes on with the last good
//! config and skips every save, so it never writes defaults over the file. A change then holds in
//! memory only. The routes that change a section add [`persistence_note`] to their `200` answer,
//! so the page can say "applied, not written to the file" and not "saved".

use serde_json::{Map, Value, json};

use crate::config::ConfigHandle;

/// `persistence_note`: `{"persisted": false}` when the file cannot take the change, else `{}`.
///
/// The field is only ever `false`, so a client that does not know it is not affected. A write
/// that fails later, on a read-only directory or a full disk, happens on the timer thread and
/// is not visible here.
pub fn persistence_note(config: &ConfigHandle) -> Map<String, Value> {
    let mut note = Map::new();
    if config.on_disk_config_invalid() {
        note.insert("persisted".to_owned(), json!(false));
    }
    note
}

/// `get_section(name)`: the section as the config holds it now, with every key it has and the
/// validators applied. The sections that the handle has no name for come back empty.
///
/// A handle with no manager has no file, so the section is read from the typed config.
pub fn read_section(config: &ConfigHandle, name: &str) -> Map<String, Value> {
    if let Some(manager) = config.manager() {
        return manager.get_section(name);
    }
    match serde_json::to_value(&*config.snapshot()) {
        Ok(Value::Object(mut sections)) => match sections.remove(name) {
            Some(Value::Object(section)) => section,
            _ => Map::new(),
        },
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle_on(text: &str) -> (tempfile::TempDir, std::sync::Arc<ConfigHandle>) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = dir.path().join("config.toml");
        std::fs::write(&file, text).expect("write the file");
        let handle = ConfigHandle::open(&file.to_string_lossy());
        (dir, handle)
    }

    #[test]
    fn a_config_that_can_be_saved_has_no_note() {
        let (_dir, handle) = handle_on("[notification]\nenabled = false\n");
        assert!(persistence_note(&handle).is_empty());
        assert!(persistence_note(&ConfigHandle::default()).is_empty());
    }

    #[test]
    fn a_file_that_cannot_be_parsed_says_the_change_is_not_persisted() {
        let (_dir, handle) = handle_on("[notification\nenabled = false\n");
        assert_eq!(
            Value::Object(persistence_note(&handle)),
            json!({"persisted": false})
        );
    }

    #[test]
    fn a_section_is_read_with_its_defaults_filled_in() {
        let (_dir, handle) = handle_on("[notification]\nweb_timeout = 7000\n");
        let section = read_section(&handle, "notification");
        assert_eq!(section["web_timeout"], json!(7000));
        assert_eq!(section["sound_volume"], json!(80));
    }

    #[test]
    fn a_handle_with_no_file_reads_the_typed_section() {
        let handle = ConfigHandle::default();
        let section = read_section(&handle, "feedback");
        assert_eq!(section["frontend_countdown"], json!(240));
        assert!(read_section(&handle, "nope").is_empty());
    }
}
