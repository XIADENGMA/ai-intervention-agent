//! Reads the byte strings that the recorders of the uploads slice write.
//!
//! A body or a file is a list of parts, so that a body of several hundred kilobytes costs a few
//! bytes in the vector file. A string part is base64. `["fill", byte, count]` repeats one byte.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;

/// The cases of one set in a vector file.
pub fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// The bytes that a list of parts stands for.
pub fn bytes_of(parts: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts.as_array().expect("a list of parts") {
        match part {
            Value::String(text) => out.extend(STANDARD.decode(text).expect("base64 part")),
            Value::Array(fill) => {
                assert_eq!(fill[0], "fill", "unknown part {part}");
                let byte = u8::try_from(fill[1].as_u64().expect("fill byte")).expect("a byte");
                let count = usize::try_from(fill[2].as_u64().expect("fill count")).expect("count");
                out.resize(out.len() + count, byte);
            }
            other => panic!("unknown part {other}"),
        }
    }
    out
}
