//! Replays `contract/vectors/web_accept.json`, recorded from Werkzeug's `Accept` code.

use ai_intervention_agent::web::accept::best_mimetype;
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

#[test]
fn the_best_media_type_is_the_one_werkzeug_picks() {
    let data = vectors::load("web_accept").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["best"].as_array().expect("best") {
        let got = best_mimetype(case["header"].as_str());
        replay.check("MIMEAccept.best", case, &json!(got), &case["out"]);
    }
    replay.finish("web_accept best");
}
