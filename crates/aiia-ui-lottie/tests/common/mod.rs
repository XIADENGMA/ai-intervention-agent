//! Helpers that the vector tests share.

use std::fmt::Write as _;

use serde_json::Value;
use sha2::{Digest, Sha256};

/// Lower-case hex of a byte string.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// The bytes that the recorders hash (`digest` in `tools/golden/js/_lottie_env.mjs`). A number is
/// the 8 bytes of its double, a string is its JSON text with a line feed, and every call ends
/// with a semicolon.
pub fn digest(calls: &[Value]) -> String {
    let mut hash = Sha256::new();
    for call in calls {
        for part in call.as_array().into_iter().flatten() {
            match part.as_f64() {
                Some(number) if part.is_number() => {
                    hash.update(b"n");
                    hash.update(number.to_be_bytes());
                }
                _ => {
                    hash.update(b"s");
                    hash.update(format!("{part}\n").as_bytes());
                }
            }
        }
        hash.update(b";");
    }
    hex(&hash.finalize())
}
