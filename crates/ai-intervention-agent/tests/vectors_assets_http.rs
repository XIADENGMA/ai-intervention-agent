//! Replays `contract/vectors/assets_http.json.gz`, recorded from Werkzeug, Flask and CPython.

use ai_intervention_agent::assets::http::{self, Conditions};
use ai_intervention_agent::assets::routing::{self, Routed};
use ai_intervention_agent::assets::{compress, mime, negotiate, serve};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text(value: &Value) -> Option<&str> {
    value.as_str()
}

#[test]
fn dates_match_python() {
    let data = vectors::load("assets_http").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "parse_date") {
        let input = text(&case[0]).expect("date text");
        let got = http::parse_date(input).map_or(Value::Null, |epoch| json!(epoch));
        replay.check("parse_date", &case[0], &got, &case[1]);
    }
    for case in cases(&data, "format_date") {
        let epoch = case[0].as_i64().expect("epoch");
        replay.check(
            "format_date",
            &case[0],
            &json!(http::format_date(epoch)),
            &case[1],
        );
    }
    replay.finish("dates");
}

#[test]
fn entity_tags_match_python() {
    let data = vectors::load("assets_http").expect("load vectors");
    let mut replay = Replay::new();
    let strong_and_weak = |tags: &http::ETags| {
        json!({
            "set": tags.is_set(),
            "star": tags.star(),
            "strong": tags.strong(),
            "weak": tags.weak(),
        })
    };
    for case in cases(&data, "parse_etags") {
        let tags = http::parse_etags(text(&case[0]));
        replay.check("parse_etags", &case[0], &strong_and_weak(&tags), &case[1]);
    }
    replay.check(
        "parse_etags(None)",
        &Value::Null,
        &strong_and_weak(&http::parse_etags(None)),
        &data["parse_etags_none"],
    );
    for case in cases(&data, "unquote_etag") {
        let got = http::unquote_etag(text(&case[0]).expect("etag"))
            .map_or(Value::Null, |(tag, weak)| json!([tag, weak]));
        replay.check("unquote_etag", &case[0], &got, &case[1]);
    }
    for case in cases(&data, "parse_if_range") {
        let parsed = http::parse_if_range(text(&case[0]));
        let got = json!({ "etag": parsed.etag, "date": parsed.date });
        replay.check("parse_if_range", &case[0], &got, &case[1]);
    }
    replay.finish("entity tags");
}

#[test]
fn ranges_match_python() {
    let data = vectors::load("assets_http").expect("load vectors");
    let lengths: Vec<u64> = cases(&data, "range_lengths")
        .iter()
        .map(|v| v.as_u64().expect("length"))
        .collect();
    let mut replay = Replay::new();
    for case in cases(&data, "parse_range") {
        let input = text(&case[0]).expect("range text");
        let got = http::parse_range(input).map_or(Value::Null, |range| {
            let for_length: serde_json::Map<String, Value> = lengths
                .iter()
                .map(|&length| {
                    let found = range
                        .for_length(length)
                        .map_or(Value::Null, |(start, stop)| json!([start, stop]));
                    (length.to_string(), found)
                })
                .collect();
            let ranges: Vec<Value> = range
                .ranges()
                .iter()
                .map(|(begin, end)| json!([begin.to_string(), end.map(|e| e.to_string())]))
                .collect();
            json!({ "units": range.units(), "ranges": ranges, "for_length": for_length })
        });
        replay.check("parse_range", &case[0], &got, &case[1]);
    }
    replay.finish("ranges");
}

#[test]
fn conditional_requests_match_python() {
    let data = vectors::load("assets_http").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "conditional") {
        let conditions = Conditions {
            range: text(&case["range"]),
            if_range: text(&case["if_range"]),
            if_modified_since: text(&case["if_modified_since"]),
            if_none_match: text(&case["if_none_match"]),
            if_match: text(&case["if_match"]),
        };
        let modified = http::is_resource_modified(
            &conditions,
            text(&case["etag"]),
            case["last_modified"].as_i64(),
            case["ignore_if_range"].as_bool().expect("flag"),
        );
        replay.check(
            "is_resource_modified",
            case,
            &json!(modified),
            &case["modified"],
        );
    }
    replay.finish("conditional requests");
}

#[test]
fn accept_encoding_matches_python() {
    let data = vectors::load("assets_http").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "accept_encoding") {
        let got: Vec<String> = http::parse_accept_encoding(text(&case[0]).expect("header"))
            .into_iter()
            .collect();
        replay.check("accept_encoding", &case[0], &json!(got), &case[1]);
    }
    replay.finish("accept-encoding");
}

#[test]
fn the_compression_choice_matches_flask_compress() {
    let data = vectors::load("assets_http").expect("load vectors");
    let set = &data["choose_algorithm"];
    let names = |key: &str| -> Vec<String> {
        set[key]
            .as_array()
            .expect("algorithm list")
            .iter()
            .map(|v| v.as_str().expect("name").to_owned())
            .collect()
    };
    assert_eq!(
        names("enabled"),
        compress::ENABLED,
        "the enabled list moved"
    );
    assert_eq!(
        names("streaming"),
        compress::STREAMING,
        "the streaming list moved"
    );
    let mut replay = Replay::new();
    for case in cases(set, "cases") {
        let header = text(&case[0]).expect("header");
        let enabled = compress::choose_algorithm(&compress::ENABLED, header);
        let streaming = compress::choose_algorithm(&compress::STREAMING, header);
        replay.check(
            "choose_algorithm(enabled)",
            &case[0],
            &json!(enabled),
            &case[1],
        );
        replay.check(
            "choose_algorithm(streaming)",
            &case[0],
            &json!(streaming),
            &case[2],
        );
    }
    replay.finish("compression choice");
}

#[test]
fn routing_matches_the_flask_url_map() {
    let data = vectors::load("assets_http").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "route") {
        let path = text(&case[0]).expect("path");
        let method = text(&case[1]).expect("method");
        let host = text(&case[2]).expect("host");
        let query = text(&case[3]).expect("query");
        let method_ok = matches!(method, "GET" | "HEAD" | "OPTIONS");
        let got = match routing::route(path, method_ok) {
            Routed::Found { endpoint, filename } => json!(["found", endpoint.name(), filename]),
            Routed::Redirect { path } => {
                let (url, header) = routing::redirect_location(Some(host), "unused", &path, query);
                json!(["redirect", url, header, routing::redirect_page(&url)])
            }
            Routed::NotFound => json!(["notfound"]),
            Routed::MethodNotAllowed => json!(["notallowed", ["GET", "HEAD", "OPTIONS"]]),
        };
        replay.check("route", &json!([path, method, host, query]), &got, &case[4]);
    }
    replay.finish("routing");
}

#[test]
fn file_names_match_python() {
    let data = vectors::load("assets_http").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "content_disposition") {
        let name = text(&case[0]).expect("name");
        replay.check(
            "content_disposition",
            &case[0],
            &json!(http::content_disposition_inline(name)),
            &case[1],
        );
    }
    for case in cases(&data, "guess_type") {
        let (kind, encoding) = mime::guess_type(text(&case[0]).expect("name"));
        replay.check("guess_type", &case[0], &json!([kind, encoding]), &case[1]);
    }
    for case in cases(&data, "safe_join") {
        let name = text(&case[0]).expect("path");
        let got = serve::safe_name(name).map_or(Value::Null, |clean| {
            json!(if clean.is_empty() {
                "D".to_owned()
            } else {
                format!("D/{clean}")
            })
        });
        replay.check("safe_join", &case[0], &got, &case[1]);
    }
    for case in cases(&data, "copy_is_stale") {
        let copy = case[0].as_f64().expect("copy");
        let source = case[1].as_f64().expect("source");
        replay.check(
            "copy_is_stale",
            &json!([copy, source]),
            &json!(negotiate::copy_is_stale(copy, source)),
            &case[2],
        );
    }
    replay.check(
        "COPY_MTIME_SLACK_SECONDS",
        &Value::Null,
        &json!(negotiate::COPY_MTIME_SLACK_SECONDS),
        &data["COPY_MTIME_SLACK_SECONDS"],
    );
    replay.finish("file names");
}
