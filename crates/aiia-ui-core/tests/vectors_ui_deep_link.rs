//! Replays `contract/vectors/ui_deep_link.json`: what `getDeepLinkedTaskIdFromUrl` makes of an
//! address. Recorded by `tools/golden/js/ui_deep_link.mjs`.
//!
//! The page decodes the query with `URLSearchParams` of the browser. The test needs the same
//! lookup on the host, so it decodes with the rules of the URL standard for
//! `application/x-www-form-urlencoded`. A case that this decoder gets wrong shows up as a failure.

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::deep_link;
use serde_json::json;

/// The bytes of a percent-encoded piece. A `%` that is not followed by two hex digits stays.
fn percent_decode(piece: &str) -> String {
    let bytes = piece.replace('+', " ").into_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|b| (*b as char).to_digit(16));
        if bytes[i] == b'%'
            && let (Some(high), Some(low)) = (hex(i + 1), hex(i + 2))
        {
            out.push((high * 16 + low) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `new URLSearchParams(search).get(name)`.
fn lookup(search: &str, name: &str) -> Option<String> {
    let query = search.strip_prefix('?').unwrap_or(search);
    query
        .split('&')
        .filter(|part| !part.is_empty())
        .find_map(|part| {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            (percent_decode(key) == name).then(|| percent_decode(value))
        })
}

#[test]
fn an_address_asks_for_the_same_task_as_in_the_old_page() {
    let vectors = vectors::load("ui_deep_link").expect("the vectors are recorded");
    let mut replay = Replay::new();
    for case in vectors["cases"].as_array().expect("cases") {
        let search = case["search"].as_str().expect("a query");
        let get = |name: &str| lookup(search, name);
        let linked = deep_link::read(search, &get);
        replay.check("task id", case, &json!(linked.task_id), &case["task_id"]);
        replay.check(
            "test flag",
            case,
            &json!(linked.bark_test),
            &case["bark_test"],
        );
    }
    replay.finish("ui_deep_link");
}
