//! What the tests that replay forms from Flask have in common: the way the recorder writes a long
//! text, a hash and an HTTP error.

use ai_intervention_agent::web::uploads::reader::FormError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A text value as the recorder wrote it: as it is, or its length and hash when it is long.
pub fn compact(value: &str) -> Value {
    let length = value.chars().count();
    if length <= 1000 {
        json!(value)
    } else {
        json!(["long", length, sha256_hex(value.as_bytes())])
    }
}

/// The error that Werkzeug raised, in the shape of the recorder.
pub fn error_json(error: FormError) -> Value {
    match error {
        FormError::TooLarge => json!({"error": {"status": 413, "name": "RequestEntityTooLarge"}}),
        FormError::Disconnected => json!({"error": {"status": 400, "name": "ClientDisconnected"}}),
    }
}
