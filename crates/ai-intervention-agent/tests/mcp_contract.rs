//! The Rust MCP server against the transcripts recorded from the Python server.
//!
//! Every scenario under `contract/mcp` runs against a fresh server process and a Python Web UI.
//! A scenario in `contract/mcp/pending.txt` may fail until it is ported; one that passes must
//! leave the list. The scenarios that wait for a timeout take tens of seconds, so they run only
//! when `AIIA_MCP_SLOW` is set.

use std::path::PathBuf;

use aiia_contract::{Layout, mcp, suite};

#[test]
fn rust_mcp_server_matches_the_golden_contract() {
    let layout = Layout::discover().expect("workspace layout");
    let binary = PathBuf::from(env!("CARGO_BIN_EXE_ai-intervention-agent"));
    let slow = std::env::var_os("AIIA_MCP_SLOW").is_some();
    let scenarios = layout
        .load_mcp_scenarios(&[], slow)
        .expect("load scenarios");
    let report = mcp::suite::verify_all(&layout, &binary, &scenarios, suite::default_jobs(), slow)
        .expect("run the MCP contract suite");
    let text = report.render(false);
    println!("{text}");
    assert!(report.ok(), "MCP contract verification failed:\n{text}");
}
