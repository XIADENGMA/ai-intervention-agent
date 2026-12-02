//! Replays `contract/vectors/mcp_pyrepr.json`: Python's `repr`, `str`, `bool` and type names, and
//! `str.isprintable()` for every code point.
//!
//! The MCP process and the config manager print values with the one copy in `config::pyrepr`.
//! `vectors_config_misc` replays the values that the config recorder chose.

use ai_intervention_agent::config::pyrepr::{
    is_printable, py_repr, py_str, py_truthy, py_type_name,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

const CODE_POINTS: usize = 0x11_0000;

#[test]
fn printing_matches_python() {
    let data = vectors::load("mcp_pyrepr").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["values"].as_array().expect("values") {
        let input = &case["in"];
        replay.check("repr", input, &json!(py_repr(input)), &case["repr"]);
        replay.check("str", input, &json!(py_str(input)), &case["str"]);
        replay.check("bool", input, &json!(py_truthy(input)), &case["bool"]);
        replay.check("type", input, &json!(py_type_name(input)), &case["type"]);
    }
    replay.finish("mcp_pyrepr");
}

#[test]
fn printable_characters_match_python_for_every_code_point() {
    let data = vectors::load("mcp_pyrepr").expect("load vectors");
    let mut python = vec![true; CODE_POINTS];
    for range in data["not_printable"].as_array().expect("ranges") {
        let first = usize::try_from(range[0].as_u64().expect("first")).expect("a code point");
        let last = usize::try_from(range[1].as_u64().expect("last")).expect("a code point");
        python[first..=last].fill(false);
    }
    let wrong: Vec<String> = (0..CODE_POINTS)
        .filter_map(|code| {
            let c = char::from_u32(u32::try_from(code).ok()?)?;
            (is_printable(c) != python[code])
                .then(|| format!("U+{code:04X}: Python says printable is {}", python[code]))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} code points differ from Python. First ones:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
