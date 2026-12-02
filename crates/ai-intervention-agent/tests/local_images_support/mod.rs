//! What the replays of the local images slice share: reading a recorded case, and the reference
//! as the recorders write it.

#![allow(dead_code)]

use ai_intervention_agent::mcp::local_images::scan::Ref;
use serde_json::{Value, json};

/// The cases of one set in a vector file.
pub fn set<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// A text field of a case.
pub fn text<'a>(case: &'a Value, key: &str) -> &'a str {
    case[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is not a string"))
}

/// The code points of a text. Python counts these, and so do the positions of the vectors.
pub fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}

/// A reference as the recorders write it:
/// `[full_start, full_end, dest_start, dest_end, dest, markdown]`.
pub fn row(found: &Ref) -> Value {
    json!([
        found.full_start,
        found.full_end,
        found.dest_start,
        found.dest_end,
        found.dest,
        found.markdown
    ])
}
