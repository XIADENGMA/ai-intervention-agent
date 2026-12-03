//! Replays `contract/vectors/system_obs_classify.json.gz`: the class that Python gives to the text
//! of the last error of a notification channel. The texts hold every form of the two status
//! patterns, digits of other scripts, letters with case twins, and random strings.

use ai_intervention_agent::web::system_health::classify_last_error;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

#[test]
fn error_texts_get_the_class_that_python_gives() {
    let data = vectors::load("system_obs_classify").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let class: Value = json!(classify_last_error(case["in"].as_str()));
        replay.check("classify", &case["in"], &class, &case["out"]);
    }
    replay.finish("system_obs_classify");
}
