//! The payload shapes of the SSE events. Port of `sse_event_schemas.py`.

use serde_json::Value;

use super::pyvalue::repr_str;

/// The payload schema of one SSE event type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventSchema {
    pub name: &'static str,
    /// Sorted. Python holds these in a `frozenset`, which has no order.
    pub required_fields: &'static [&'static str],
    /// Sorted.
    pub optional_fields: &'static [&'static str],
    pub description: &'static str,
    /// The Python source files that emit the event, as `sse_event_schemas.py` names them.
    pub emitted_by: &'static [&'static str],
}

/// The registered events, in the order of the Python dict.
pub const EVENT_SCHEMAS: [EventSchema; 4] = [
    EventSchema {
        name: "task_changed",
        required_fields: &["new_status", "old_status", "task_id"],
        optional_fields: &["stats"],
        description: "A feedback task was created (``old_status`` is null) or moved between states (pending → active → completed, or removed at any point), or, with ``old_status == new_status``, its countdown changed (extend / freeze, or a new default countdown in the config). The last case only asks subscribers to re-read the task list. The page and the VS Code panel do exactly that, using nothing else of the payload (their debug logs print it); the VS Code extension host shows ``stats`` in its status bar at once, then polls. ``stats`` field (optional) carries the current per-status task counts so subscribers can refresh totals without an extra API call.",
        emitted_by: &["src/ai_intervention_agent/web_ui_routes/task.py"],
    },
    EventSchema {
        name: "config_changed",
        required_fields: &["hint", "reason"],
        optional_fields: &[],
        description: "The configuration changed, by either of two routes: the file watcher saw ``config.toml`` change on disk (a hand edit, another process), or this process changed a setting (the settings page, the network-security save, an import or a restore), which is sent at once, before the debounced save writes the file. At most one event per 250 ms. ``reason`` is ``config_file_modified`` for both, so a subscriber cannot tell them apart: the page shows the hint except for 5 s after its own save, the VS Code panel syncs its language, and the extension host syncs its language and shows the hint in the status bar for 6 s.",
        emitted_by: &["src/ai_intervention_agent/web_ui_config_sync.py"],
    },
    EventSchema {
        name: "log_level_changed",
        required_fields: &["changed_by", "logger", "new_level", "old_level"],
        optional_fields: &[],
        description: "An admin successfully invoked ``POST /api/system/log-level``. Server-only: no page, panel or extension of this project handles it. It is there for outside subscribers of ``GET /api/events``, such as a monitoring dashboard that shows operators the runtime log-level dial moved. ``changed_by`` is the client IP (or ``unknown`` if not determinable).",
        emitted_by: &["src/ai_intervention_agent/web_ui_routes/system.py"],
    },
    EventSchema {
        name: "oversize_drop",
        required_fields: &["limit_bytes", "original_event_type", "size_bytes"],
        optional_fields: &[],
        description: "The SSE bus itself replaced a fan-out attempt when the serialized payload exceeded ``_OVERSIZE_LIMIT_BYTES``. Server-only, like ``log_level_changed``: no client of this project handles it; an outside subscriber can warn on it or count it in observability metrics. Not emitted by feature code directly: it is the bus's self-protective replacement path.",
        emitted_by: &["src/ai_intervention_agent/web_ui_routes/task.py"],
    },
];

/// The registered event type names, sorted.
pub fn get_known_event_types() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = EVENT_SCHEMAS.iter().map(|schema| schema.name).collect();
    names.sort_unstable();
    names
}

pub fn get_schema(event_type: &str) -> Option<&'static EventSchema> {
    EVENT_SCHEMAS
        .iter()
        .find(|schema| schema.name == event_type)
}

/// What is wrong with `payload` as a payload of `event_type`. An empty list means that it
/// fits. A JSON `null` is Python's `None`.
///
/// Missing required fields come first, in sorted order, then fields that the schema does not
/// list, in payload order. Python lists the missing ones in the iteration order of a
/// `frozenset` of strings, which changes from one process to the next.
pub fn validate_payload(event_type: &str, payload: Option<&Value>) -> Vec<String> {
    let Some(schema) = get_schema(event_type) else {
        return vec![format!("unknown event_type: {}", repr_str(event_type))];
    };
    let event = repr_str(event_type);
    let fields = match payload {
        None | Some(Value::Null) => {
            return vec![format!(
                "event_type {event} requires payload dict, got None"
            )];
        }
        Some(Value::Object(fields)) => fields,
        Some(other) => {
            return vec![format!(
                "event_type {event} requires payload dict, got {}",
                type_name(other)
            )];
        }
    };
    let mut violations = Vec::new();
    for required in schema.required_fields {
        if !fields.contains_key(*required) {
            violations.push(format!(
                "event_type {event}: missing required field {}",
                repr_str(required)
            ));
        }
    }
    for key in fields.keys() {
        let allowed = schema.required_fields.contains(&key.as_str())
            || schema.optional_fields.contains(&key.as_str());
        if !allowed {
            violations.push(format!(
                "event_type {event}: unexpected field {} (not in required or optional)",
                repr_str(key)
            ));
        }
    }
    violations
}

/// `type(value).__name__` of the Python object that `json.loads` makes.
fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(number) if number.is_i64() || number.is_u64() => "int",
        Value::Number(_) => "float",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}
