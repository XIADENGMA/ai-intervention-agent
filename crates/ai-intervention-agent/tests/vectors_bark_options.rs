//! Replays `contract/vectors/bark_options.json.gz`, recorded from `bark_options.py`.

use ai_intervention_agent::notify::bark_options as bark;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Map, Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn object(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn bark_options_match_python() {
    let data = vectors::load("bark_options").expect("load vectors");
    let mut replay = Replay::new();

    type Normalizer = fn(&Value) -> Value;
    let scalar: [(&str, Normalizer); 7] = [
        ("as_flag", |v| json!(bark::as_flag(v))),
        ("normalize_bark_level", |v| {
            json!(bark::normalize_bark_level(v))
        }),
        ("normalize_bark_is_archive", |v| {
            json!(bark::normalize_bark_is_archive(v))
        }),
        ("normalize_bark_volume", |v| {
            json!(bark::normalize_bark_volume(v))
        }),
        ("normalize_bark_ttl", |v| json!(bark::normalize_bark_ttl(v))),
        ("normalize_bark_sound", |v| {
            json!(bark::normalize_bark_sound(v))
        }),
        ("normalize_bark_image", |v| {
            json!(bark::normalize_bark_image(v))
        }),
    ];
    for (name, function) in scalar {
        for case in cases(&data, name) {
            replay.check(name, &case["in"], &function(&case["in"]), &case["out"]);
        }
    }
    for case in cases(&data, "normalize_bark_line") {
        let got = json!(bark::normalize_bark_line(&case["in"], bark::BARK_LINE_MAX));
        replay.check("normalize_bark_line", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "normalize_bark_line_limits") {
        let limit = case["limit"].as_u64().expect("limit") as usize;
        let got = json!(bark::normalize_bark_line(&case["in"], limit));
        replay.check("normalize_bark_line limit", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "camel_case_name") {
        let got = json!(bark::camel_case_name(case["in"].as_str().expect("key")));
        replay.check("camel_case_name", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "unusable_option_fields") {
        let got = json!(bark::unusable_option_fields(&object(&case["in"])));
        replay.check("unusable_option_fields", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "payload_options") {
        let got = Value::Object(bark::payload_options(&object(&case["config"])));
        replay.check("payload_options", &case["config"], &got, &case["out"]);
    }
    for case in cases(&data, "encoded_size") {
        let got = json!(bark::encoded_size(&case["in"]));
        replay.check("encoded_size", &case["in"], &got, &case["out"]);
    }
    for case in cases(&data, "fit_to_bytes") {
        let limit = case["limit"].as_u64().expect("limit") as usize;
        let got = json!(bark::fit_to_bytes(
            case["text"].as_str().expect("text"),
            limit
        ));
        replay.check(
            "fit_to_bytes",
            &json!([case["text"], case["limit"]]),
            &got,
            &case["out"],
        );
    }
    for case in cases(&data, "finish_payload") {
        let mut body = object(&case["bark_data"]);
        let metadata = case["metadata"].as_object().cloned();
        bark::finish_payload(&mut body, &object(&case["config"]), metadata.as_ref());
        let input = json!([case["bark_data"], case["config"], case["metadata"]]);
        replay.check("finish_payload", &input, &Value::Object(body), &case["out"]);
    }
    replay.finish("bark_options");
}

#[test]
fn constants_match_python() {
    let data = vectors::load("bark_options").expect("load vectors");
    let constants = &data["constants"];
    assert_eq!(constants["BARK_LEVELS"], json!(bark::BARK_LEVELS));
    assert_eq!(
        constants["BARK_ARCHIVE_MODES"],
        json!(bark::BARK_ARCHIVE_MODES)
    );
    assert_eq!(constants["BARK_VOLUME_MIN"], json!(bark::BARK_VOLUME_MIN));
    assert_eq!(constants["BARK_VOLUME_MAX"], json!(bark::BARK_VOLUME_MAX));
    assert_eq!(constants["BARK_TTL_MAX"], json!(bark::BARK_TTL_MAX));
    assert_eq!(constants["BARK_LINE_MAX"], json!(bark::BARK_LINE_MAX));
    assert_eq!(constants["BARK_IMAGE_MAX"], json!(bark::BARK_IMAGE_MAX));
    assert_eq!(
        constants["BARK_PAYLOAD_BUDGET"],
        json!(bark::BARK_PAYLOAD_BUDGET)
    );
    assert_eq!(
        constants["BARK_FULL_MESSAGE_MAX"],
        json!(bark::BARK_FULL_MESSAGE_MAX)
    );
    assert_eq!(
        constants["BARK_FULL_MESSAGE_KEY"],
        json!(bark::BARK_FULL_MESSAGE_KEY)
    );
    let defaults = constants["BARK_OPTION_DEFAULTS"]
        .as_object()
        .expect("defaults");
    assert_eq!(defaults.len(), bark::OPTION_KEYS.len());
    for key in bark::OPTION_KEYS {
        assert_eq!(
            Some(&bark::default_option(key).expect("default")),
            defaults.get(key),
            "{key}"
        );
    }
}
