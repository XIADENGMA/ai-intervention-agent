//! The in-flight file: the events that the manager has made and not finished.
//!
//! The manager writes the file each time an event starts or ends. After a crash the next start
//! reads it back, only to show in `get_status` what the last run left undone. Nothing is sent
//! again. The file holds the titles and bodies of notifications, so only the owner may read it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::config::files::{self, AtomicWrite};

use super::models::NotificationEvent;
use super::pyjson::dumps_compact;

/// The name of the file inside the directory of the config file.
pub const FILE_NAME: &str = "notification_inflight.json";
/// The layout of the file. A file with another number is ignored.
pub const SCHEMA_VERSION: i64 = 1;
/// How long an entry stays worth showing. An older one is dropped at load.
pub const TTL_SECONDS: f64 = 300.0;

const SECONDS_PER_DAY: i64 = 86_400;
const MICROS_PER_SECOND: f64 = 1_000_000.0;

/// Where the file is, if anywhere. Without a directory nothing is written or read.
#[derive(Debug, Clone)]
pub struct InflightStore {
    path: Option<PathBuf>,
}

impl InflightStore {
    pub fn new(dir: Option<&Path>) -> Self {
        Self {
            path: dir.map(|dir| dir.join(FILE_NAME)),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Write `events`, each with the time of the write. A failure is logged and dropped: the
    /// file never stops a notification.
    pub fn save(&self, events: &[NotificationEvent], saved_at_ts: f64) {
        let Some(path) = &self.path else {
            return;
        };
        let Some(saved_at) = utc_isoformat(saved_at_ts) else {
            tracing::debug!(
                saved_at_ts,
                "the time of the in-flight file is out of range"
            );
            return;
        };
        let entries: Vec<Value> = events
            .iter()
            .map(|event| {
                let mut entry = event.to_json();
                if let Value::Object(map) = &mut entry {
                    map.insert("saved_at_ts".to_owned(), Value::from(saved_at_ts));
                }
                entry
            })
            .collect();
        let mut payload = Map::new();
        payload.insert("schema_version".to_owned(), Value::from(SCHEMA_VERSION));
        payload.insert("saved_at".to_owned(), Value::from(saved_at));
        payload.insert("events".to_owned(), Value::Array(entries));
        let text = dumps_compact(&Value::Object(payload));
        if let Err(error) = write_replacing(path, &text) {
            tracing::debug!(%error, "the in-flight events could not be saved");
        }
    }

    /// Remove the file, which is what remains true when no event is in flight.
    pub fn clear(&self) {
        if let Some(path) = &self.path {
            let _ = fs::remove_file(path);
        }
    }

    /// The entries of the file that are still worth showing at `now`. Every failure gives an
    /// empty list.
    pub fn load(&self, now: f64) -> Vec<Value> {
        let Some(path) = &self.path else {
            return Vec::new();
        };
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => {
                tracing::warn!(%error, "the record of unfinished notifications could not be read");
                return Vec::new();
            }
        };
        let data: Value = match String::from_utf8(bytes)
            .map_err(|error| error.to_string())
            .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))
        {
            Ok(data) => data,
            Err(error) => {
                tracing::warn!(%error, "the record of unfinished notifications is damaged");
                return Vec::new();
            }
        };
        let Value::Object(data) = data else {
            return Vec::new();
        };
        if !data.get("schema_version").is_some_and(is_schema_version) {
            tracing::warn!(
                schema_version = ?data.get("schema_version"),
                "the schema of the record of unfinished notifications does not match"
            );
            return Vec::new();
        }
        let Some(Value::Array(entries)) = data.get("events") else {
            return Vec::new();
        };
        entries
            .iter()
            .filter(|entry| {
                let Value::Object(entry) = entry else {
                    return false;
                };
                let saved_at_ts = match entry.get("saved_at_ts") {
                    None => Some(0.0),
                    Some(Value::Number(number)) => number.as_f64(),
                    Some(Value::Bool(flag)) => Some(f64::from(u8::from(*flag))),
                    Some(_) => None,
                };
                saved_at_ts.is_some_and(|saved_at_ts| now - saved_at_ts <= TTL_SECONDS)
            })
            .cloned()
            .collect()
    }
}

/// `schema_version == 1` in Python, where `1.0` and `True` are equal to 1 too.
fn is_schema_version(value: &Value) -> bool {
    match value {
        Value::Number(number) => number.as_f64() == Some(SCHEMA_VERSION as f64),
        Value::Bool(flag) => *flag,
        _ => false,
    }
}

/// Write beside the file and rename over it, so that a reader never sees half a file.
///
/// The write is the one that the config and the task file use ([`files::atomic_write_text`]):
/// each write has a temporary file of its own, created with mode 0600, flushed to the disk and
/// renamed over the real file. The file holds the titles and bodies of notifications, so the file
/// that replaces the real one is 0600 as well, whatever mode the old one had
/// (`test_files_with_secrets_are_owner_only_r827`).
///
/// The Python version, and the first port of it, wrote through one fixed name. Two processes that
/// share the folder (the MCP process and a Web UI) could then write into that one file and
/// rename a half written copy into place (review round 3, finding B1).
///
/// The fixed name is still removed. A version that used it and was killed before the rename
/// left a file under it, and the old code got rid of that file by renaming it away at the next
/// write (`a_leftover_temporary_file_from_an_older_version_does_not_leak_its_mode`).
fn write_replacing(path: &Path, text: &str) -> io::Result<()> {
    let directory = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::create_dir_all(directory)?;
    let mut fixed_name = path.as_os_str().to_owned();
    fixed_name.push(".tmp");
    let _ = fs::remove_file(PathBuf::from(fixed_name));
    files::atomic_write_text(
        path,
        text,
        AtomicWrite {
            temp_prefix: ".notification_inflight_",
            ..AtomicWrite::default()
        },
    )
}

/// `datetime.fromtimestamp(timestamp, UTC).isoformat()`: the microseconds are rounded half to
/// even and left out when zero. `None` for a time that Python cannot make a `datetime` of.
pub fn utc_isoformat(timestamp: f64) -> Option<String> {
    if !timestamp.is_finite() {
        return None;
    }
    let whole = timestamp.trunc();
    let mut micros = ((timestamp - whole) * MICROS_PER_SECOND).round_ties_even();
    let mut seconds = whole;
    if micros >= MICROS_PER_SECOND {
        micros -= MICROS_PER_SECOND;
        seconds += 1.0;
    } else if micros < 0.0 {
        micros += MICROS_PER_SECOND;
        seconds -= 1.0;
    }
    if seconds.abs() > 1.0e12 {
        return None;
    }
    let seconds = seconds as i64;
    let micros = micros as u32;
    let (year, month, day) = civil_from_days(seconds.div_euclid(SECONDS_PER_DAY));
    if !(1..=9999).contains(&year) {
        return None;
    }
    let of_day = seconds.rem_euclid(SECONDS_PER_DAY);
    let (hour, minute, second) = (of_day / 3600, of_day % 3600 / 60, of_day % 60);
    let mut text = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}");
    if micros != 0 {
        text.push_str(&format!(".{micros:06}"));
    }
    text.push_str("+00:00");
    Some(text)
}

/// The proleptic Gregorian date of a day count from 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400;
    (if month <= 2 { year + 1 } else { year }, month, day)
}
