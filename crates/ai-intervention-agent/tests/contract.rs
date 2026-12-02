//! The Rust server against the golden files recorded from the Python oracle.
//!
//! Every scenario under `contract/scenarios` runs against a fresh server process. A scenario in
//! `contract/pending.txt` may fail until it is ported; one that passes must leave the list.

use std::path::PathBuf;

use aiia_contract::{Layout, suite};

#[test]
fn rust_server_matches_the_golden_contract() {
    let layout = Layout::discover().expect("workspace layout");
    let binary = PathBuf::from(env!("CARGO_BIN_EXE_ai-intervention-agent"));
    let scenarios = layout.load_scenarios(&[]).expect("load scenarios");
    let report = suite::verify_all(&layout, &binary, &scenarios, suite::default_jobs(), true)
        .expect("run the contract suite");
    let text = report.render(false);
    println!("{text}");
    assert!(report.ok(), "contract verification failed:\n{text}");
}
