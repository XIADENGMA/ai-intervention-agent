//! `AI_AGENT_ENABLE_SWAGGER=1` on the real binary.
//!
//! Python mounts a live Swagger UI when the switch is on. The user decided on 2026-12-03 that the
//! port keeps the fixed fallback page and builds no live UI (decision `swagger-live-open`). So the
//! Rust server must answer with the switch on as the Python server answers with it off: the same
//! page on both paths, the same refusals for the other methods, and no documentation files.
//!
//! The test runs the scenario `misc_apidocs` against the binary with the variable set, and
//! compares every answer with the golden file that the oracle recorded with the variable unset.
//! Locks the part of `tests/test_lazy_swagger_optin_r23_3.py::TestEnabledPath` that Rust keeps.
//! The three cases of that class need a live Swagger UI: they judge as `n/a`.

use std::path::Path;

use aiia_contract::{Layout, verify};

#[test]
fn the_switch_on_gives_the_page_that_python_gives_with_the_switch_off() {
    let layout = Layout::discover().expect("workspace layout");
    // The filter of `load_scenarios` matches a part of a name, so it also picks
    // `misc_apidocs_switch_off`.
    let mut scenario = layout
        .load_scenarios(&["misc_apidocs".to_owned()])
        .expect("the scenario of the fallback page")
        .into_iter()
        .find(|scenario| scenario.name == "misc_apidocs")
        .expect("a scenario named misc_apidocs");
    scenario
        .env
        .insert("AI_AGENT_ENABLE_SWAGGER".to_owned(), "1".to_owned());

    let binary = Path::new(env!("CARGO_BIN_EXE_ai-intervention-agent"));
    let mismatches = verify(&layout, binary, &scenario).expect("run the scenario");

    assert!(
        mismatches.is_empty(),
        "with the switch on the answers differ from the golden file:\n{}",
        mismatches
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
}
