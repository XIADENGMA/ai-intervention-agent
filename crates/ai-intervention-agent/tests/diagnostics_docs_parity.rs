//! What the guides say about `aiia://server/info`, checked against what the server answers.
//!
//! This is the Rust form of `tests/test_diagnostics_docs_say_what_exists_r1085.py`. It locks:
//!
//! * The key tables of `docs/mcp_tools.md` and `docs/mcp_tools.zh-CN.md`: the top-level keys of
//!   the answer, the keys inside each block, and that both languages name the same keys.
//! * The description of the resource names every top-level key.
//! * No client of the project names `/api/system/sse-stats` or `/api/system/recent-logs`, and
//!   the resource asks the Web UI for both.
//!
//! The Python test took the real answer from `server_info_resource()` with a Flask test client
//! behind it. This file asks a real `InfoSource` in four states against a stand-in Web UI: not
//! running, running, running and read a second time inside the one-second cache, and running but
//! failing every request. The state with failures is new. The Rust docs name `probe_error` of
//! `task_queue`, and no other state shows it.
//!
//! The `process` block has two shapes. A Unix system gives the three numbers of `getrusage`. A
//! system without it gives `resource_error` in their place. The guides name both, and the host
//! shows one, so the check adds the keys of the other shape to the keys it saw.
//!
//! The Python test also read the OpenAPI text of the two routes. The Rust server has no OpenAPI
//! text for a route, because `/apidocs` is a fixed page (decision `swagger-live-open`), so that
//! half has no Rust form.

mod gap_mcp_support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ai_intervention_agent::mcp::logring::LogRing;
use ai_intervention_agent::mcp::server_info::{ErrorStats, InfoSource};
use ai_intervention_agent::mcp::web_client::WebClient;
use gap_mcp_support::{FakeUi, Reply, build, closed_port, fast};
use regex::Regex;
use serde_json::{Value, json};

const DOCS: [(&str, &str); 2] = [
    ("docs/mcp_tools.md", "#### Server self-info resource"),
    ("docs/mcp_tools.zh-CN.md", "#### Server 自检 resource"),
];
/// The blocks whose keys are the same in every answer. A block that failed says so in an
/// `error` key instead, and that is not an answer this test asks for.
const FIXED_BLOCKS: [&str; 8] = [
    "build",
    "runtime",
    "process",
    "fastmcp",
    "web_ui",
    "task_queue",
    "interactive_feedback",
    "recent_logs",
];
const STATS: &str = "/api/system/sse-stats";
const LOGS: &str = "/api/system/recent-logs";
const DIAGNOSTIC_ENDPOINTS: [&str; 2] = [STATS, LOGS];
const SERVER_INFO_SOURCE: &str = "crates/ai-intervention-agent/src/mcp/server_info.rs";
const RESOURCE_DATA: &str = "crates/ai-intervention-agent/src/mcp/handshake/resource.json";

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(relative: &str) -> String {
    let path = repository().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

// ---------------------------------------------------------------------------------------------
// The scanners
// ---------------------------------------------------------------------------------------------

fn names_in_backticks(cell: &str) -> Vec<String> {
    let identifier = Regex::new(r"`([a-z][a-z0-9_]*)`").expect("the identifier pattern is valid");
    identifier
        .captures_iter(cell)
        .map(|hit| hit[1].to_owned())
        .collect()
}

/// `(names in backticks of the first cell, of the second cell)` of each table row under
/// `heading`, up to the next `####`. Only a lower-case identifier counts as a name: a backticked
/// URL or command in a cell is prose.
fn table_rows(markdown: &str, heading: &str) -> Vec<(Vec<String>, Vec<String>)> {
    let (_, after) = markdown
        .split_once(heading)
        .unwrap_or_else(|| panic!("no heading {heading:?}"));
    let section = after.split("\n#### ").next().unwrap_or(after);
    section
        .lines()
        .filter(|line| line.starts_with("| `"))
        .map(|line| {
            let inner = line.trim().trim_matches('|');
            let (first, second) = inner.split_once('|').unwrap_or((inner, ""));
            (
                names_in_backticks(first.trim()),
                names_in_backticks(second.trim()),
            )
        })
        .collect()
}

fn files_under(folder: &Path, keep: &dyn Fn(&str) -> bool, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            files_under(&path, keep, found);
        } else if path
            .file_name()
            .is_some_and(|name| keep(&name.to_string_lossy()))
        {
            found.push(path);
        }
    }
}

fn is_source(name: &str, suffix: &str) -> bool {
    name.ends_with(suffix) && !name.ends_with(".min.js")
}

/// The files of the clients of the project: the scripts and templates of the page, the Rust
/// sources and the loader of the page, and the sources of the panel and of the extension host.
/// The minified copies say the same as their sources.
fn client_files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let assets = root.join("src/ai_intervention_agent");
    files_under(
        &assets.join("static"),
        &|name| is_source(name, ".js"),
        &mut found,
    );
    if let Ok(entries) = fs::read_dir(assets.join("templates")) {
        found.extend(
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "html")),
        );
    }
    if let Ok(entries) = fs::read_dir(root.join("packages/vscode")) {
        found.extend(
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name().is_some_and(|name| {
                        let name = name.to_string_lossy();
                        name.ends_with(".ts") || is_source(&name, ".js")
                    })
                }),
        );
    }
    if let Ok(entries) = fs::read_dir(root.join("crates")) {
        for entry in entries.filter_map(Result::ok) {
            if !entry.file_name().to_string_lossy().starts_with("aiia-ui") {
                continue;
            }
            files_under(
                &entry.path().join("src"),
                &|name| name.ends_with(".rs"),
                &mut found,
            );
            files_under(
                &entry.path().join("loader"),
                &|name| is_source(name, ".js"),
                &mut found,
            );
        }
    }
    found.sort();
    found
}

/// The client files, relative to `root`, whose text names `endpoint`.
fn callers_of(endpoint: &str, root: &Path) -> Vec<String> {
    client_files(root)
        .into_iter()
        .filter(|path| fs::read_to_string(path).is_ok_and(|text| text.contains(endpoint)))
        .map(|path| {
            path.strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The real answers
// ---------------------------------------------------------------------------------------------

/// An info source that reads from the Web UI on `port`.
fn source(port: u16) -> InfoSource {
    let built = build(port, fast(), |_| {});
    InfoSource::new(
        Arc::clone(&built.config),
        Arc::new(|_: &str| None),
        WebClient::new().expect("a client"),
        Arc::clone(&built.service),
        LogRing::new(),
        ErrorStats::new(),
    )
}

/// The answers of the resource with the Web UI not running, running, running and read a second
/// time inside the cache, and failing every request. Also the paths that the Web UI was asked
/// for.
async fn real_answers() -> (Vec<Value>, Vec<String>) {
    let mut answers = vec![source(closed_port()).read().await];

    let ui = FakeUi::start().await;
    ui.answer(
        "GET",
        "/api/tasks",
        Reply::Json(
            200,
            json!({"success": true, "stats": {"total": 0, "pending": 0, "active": 0}, "tasks": []}),
        ),
    );
    ui.answer(
        "GET",
        STATS,
        Reply::Json(
            200,
            json!({"success": true, "emit_total": 4, "latest_event_id": 4, "gap_warnings_emitted": 0,
                   "backpressure_discards": 0, "subscriber_count": 1, "history_size": 4,
                   "heartbeat_total": 2, "oversize_drops": 0, "emit_by_type": {"task_changed": 4}}),
        ),
    );
    ui.answer(
        "GET",
        LOGS,
        Reply::Json(
            200,
            json!({"success": true, "count": 1, "entries": [{"ts_unix": 1, "message": "a"}]}),
        ),
    );
    let running = source(ui.port);
    answers.push(running.read().await);
    answers.push(running.read().await);

    for prefix in ["/api/tasks", STATS, LOGS] {
        ui.answer("GET", prefix, Reply::Json(500, json!({"success": false})));
    }
    answers.push(source(ui.port).read().await);

    let asked = ui
        .all_hits()
        .into_iter()
        .map(|hit| match hit.query {
            Some(query) => format!("{}?{query}", hit.path),
            None => hit.path,
        })
        .collect();
    (answers, asked)
}

fn keys_of(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .unwrap_or_else(|| panic!("{value} is not an object"))
        .keys()
        .cloned()
        .collect()
}

/// `{block: the keys it has in any of the answers}` for every top-level key that holds an
/// object.
fn nested_keys(answers: &[Value]) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for answer in answers {
        for (block, value) in answer.as_object().expect("an object") {
            if value.is_object() {
                found
                    .entry(block.clone())
                    .or_default()
                    .extend(keys_of(value));
            }
        }
    }
    found
}

/// The keys of the shape of `process` that this host does not show. A Unix system shows the
/// three numbers of `getrusage` and never `resource_error`. Any other system shows
/// `resource_error` and not the numbers.
fn keys_of_the_other_process_shape() -> &'static [&'static str] {
    if cfg!(unix) {
        &["resource_error"]
    } else {
        &["peak_rss_bytes", "user_cpu_seconds", "sys_cpu_seconds"]
    }
}

fn keys_a_block_may_have(
    real: &BTreeMap<String, BTreeSet<String>>,
    block: &str,
) -> BTreeSet<String> {
    let mut keys = real.get(block).cloned().unwrap_or_default();
    if block == "process" {
        keys.extend(
            keys_of_the_other_process_shape()
                .iter()
                .map(|key| (*key).to_owned()),
        );
    }
    keys
}

// ---------------------------------------------------------------------------------------------
// The docs
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn the_table_lists_exactly_the_top_level_keys() {
    let (answers, _asked) = real_answers().await;
    let real = keys_of(&answers[0]);
    for answer in &answers {
        assert_eq!(
            keys_of(answer),
            real,
            "the top-level keys differ between the states, so the table cannot be held to one list"
        );
    }
    for (doc, heading) in DOCS {
        let rows = table_rows(&read(doc), heading);
        let listed: Vec<String> = rows.iter().flat_map(|(keys, _)| keys.clone()).collect();
        let documented: BTreeSet<String> = listed.iter().cloned().collect();
        assert_eq!(
            listed.len(),
            documented.len(),
            "{doc}: a key is listed twice: {listed:?}"
        );
        assert_eq!(
            documented,
            real,
            "{doc} lists {documented:?}; the resource answers {real:?}. Missing from the doc: {:?}; named in the doc but not answered: {:?}",
            real.difference(&documented).collect::<Vec<_>>(),
            documented.difference(&real).collect::<Vec<_>>()
        );
    }
}

#[tokio::test]
async fn the_keys_named_inside_a_block_are_the_keys_the_block_has() {
    let (answers, _asked) = real_answers().await;
    let real = nested_keys(&answers);
    for (doc, heading) in DOCS {
        let rows = table_rows(&read(doc), heading);
        let has_row: BTreeSet<&str> = rows
            .iter()
            .filter(|(keys, _)| keys.len() == 1)
            .map(|(keys, _)| keys[0].as_str())
            .collect();
        for block in FIXED_BLOCKS {
            assert!(
                has_row.contains(block),
                "{doc}: no row for {block}, so its keys are not checked"
            );
        }
        for (keys, nested) in &rows {
            if keys.len() != 1 {
                assert!(
                    nested.is_empty(),
                    "{doc}: {keys:?} are plain values, they have no keys"
                );
                continue;
            }
            let block = keys[0].as_str();
            let named: BTreeSet<String> = nested.iter().cloned().collect();
            let may_have = keys_a_block_may_have(&real, block);
            if FIXED_BLOCKS.contains(&block) {
                assert_eq!(
                    named, may_have,
                    "{doc}: `{block}` names {named:?}; the block answers {may_have:?}"
                );
            } else {
                assert!(
                    named.is_subset(&may_have),
                    "{doc}: `{block}` names {:?}, which the block does not have (it has {may_have:?})",
                    named.difference(&may_have).collect::<Vec<_>>()
                );
            }
        }
    }
}

#[test]
fn the_loose_block_still_names_some_of_its_keys() {
    // The subset check above passes for an emptied cell. The fixed blocks are held by equality.
    for (doc, heading) in DOCS {
        let rows = table_rows(&read(doc), heading);
        let by_block: BTreeMap<&str, &Vec<String>> = rows
            .iter()
            .filter(|(keys, _)| keys.len() == 1)
            .map(|(keys, nested)| (keys[0].as_str(), nested))
            .collect();
        let loose: Vec<&str> = by_block
            .keys()
            .copied()
            .filter(|block| {
                !FIXED_BLOCKS.contains(block) && !["error_stats", "middleware"].contains(block)
            })
            .collect();
        assert_eq!(
            loose,
            ["sse_bus"],
            "{doc}: the blocks held loosely are {loose:?}"
        );
        assert!(
            !by_block["sse_bus"].is_empty(),
            "{doc}: `sse_bus` names none of its keys"
        );
    }
}

#[test]
fn both_languages_document_the_same_keys() {
    // The same keys in each row. The order of the rows is the order of each language.
    let tables: Vec<BTreeMap<Vec<String>, Vec<String>>> = DOCS
        .iter()
        .map(|(doc, heading)| {
            table_rows(&read(doc), heading)
                .into_iter()
                .map(|(keys, mut nested)| {
                    nested.sort();
                    (keys, nested)
                })
                .collect()
        })
        .collect();
    assert_eq!(
        tables[0], tables[1],
        "the two tables differ in the keys they name"
    );
}

#[test]
fn the_process_block_has_both_shapes_in_the_code() {
    // The guides name `resource_error`, the host shows the numbers, or the other way round. The
    // code must still be able to show the shape that this host does not.
    let code = read(SERVER_INFO_SOURCE);
    for key in [
        "resource_error",
        "peak_rss_bytes",
        "user_cpu_seconds",
        "sys_cpu_seconds",
    ] {
        assert!(
            code.contains(&format!("\"{key}\"")),
            "{SERVER_INFO_SOURCE} no longer builds the key {key}"
        );
    }
    assert!(
        code.contains("getrusage("),
        "{SERVER_INFO_SOURCE} no longer calls getrusage, which the guides name as the source"
    );
}

#[tokio::test]
async fn a_unix_host_shows_the_numbers_of_getrusage_and_the_guides_say_where_they_come_from() {
    let (answers, _asked) = real_answers().await;
    if cfg!(unix) {
        for answer in &answers {
            let process = answer["process"].as_object().expect("a process block");
            for key in ["peak_rss_bytes", "user_cpu_seconds", "sys_cpu_seconds"] {
                assert!(
                    process.contains_key(key),
                    "a Unix host lacks {key}: {process:?}"
                );
            }
            assert!(
                !process.contains_key("resource_error"),
                "a Unix host shows resource_error: {process:?}"
            );
        }
    }
    for (doc, _) in DOCS {
        let text = read(doc);
        let row = text
            .lines()
            .find(|line| line.starts_with("| `process`"))
            .unwrap_or_else(|| panic!("{doc}: no row for process"));
        assert!(
            row.contains("getrusage"),
            "{doc}: the row of `process` does not say that the numbers come from getrusage"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The description of the resource
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn the_description_of_the_resource_names_every_top_level_key() {
    let (answers, _asked) = real_answers().await;
    let data: Value = serde_json::from_str(&read(RESOURCE_DATA)).expect("resource.json is JSON");
    let description = data["description"].as_str().expect("a description");
    let missing: Vec<String> = keys_of(&answers[0])
        .into_iter()
        .filter(|key| {
            !Regex::new(&format!(r"\b{}\b", regex::escape(key)))
                .expect("the key pattern is valid")
                .is_match(description)
        })
        .collect();
    assert!(
        missing.is_empty(),
        "the description of aiia://server/info does not name {missing:?}: {description:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// The endpoints
// ---------------------------------------------------------------------------------------------

#[test]
fn no_client_of_this_project_names_the_diagnostic_endpoints() {
    let files = client_files(&repository());
    assert!(
        files.len() > 100,
        "the scan reads only {} client files, so it may be reading nothing",
        files.len()
    );
    for endpoint in DIAGNOSTIC_ENDPOINTS {
        let callers = callers_of(endpoint, &repository());
        assert!(
            callers.is_empty(),
            "a client now calls {endpoint}: {callers:?}. The resource is the one caller. Change this test and the docs that say so together"
        );
    }
}

#[tokio::test]
async fn the_resource_asks_the_web_ui_for_both_endpoints() {
    let (_answers, asked) = real_answers().await;
    for endpoint in DIAGNOSTIC_ENDPOINTS {
        assert!(
            asked.iter().any(|path| path.starts_with(endpoint)),
            "the resource never asked for {endpoint}; asked for {asked:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The scanners find what is there
// ---------------------------------------------------------------------------------------------

/// A folder under the system temporary directory that is removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("aiia-diagnostics-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a scratch folder");
        Self(path)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        fs::write(path, text).expect("a file");
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn table_rows_reads_names_in_backticks_of_each_cell() {
    let markdown = [
        "intro",
        "#### The section",
        "",
        "| Key | What it holds |",
        "| --- | --- |",
        "| `a`, `b` | plain, with `GET /x` and `Not_An_Identifier` |",
        "| `block` | `one`, `two`, \"value\" |",
        "#### The next section",
        "| `late` | `row` |",
    ]
    .join("\n");
    let strings = |items: &[&str]| {
        items
            .iter()
            .map(|item| (*item).to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        table_rows(&markdown, "#### The section"),
        [
            (strings(&["a", "b"]), strings(&[])),
            (strings(&["block"]), strings(&["one", "two"])),
        ]
    );
}

#[test]
fn table_rows_keeps_a_pipe_inside_the_second_cell() {
    let rows = table_rows("#### S\n| `k` | `x` | `y` |", "#### S");
    assert_eq!(
        rows,
        [(vec!["k".to_owned()], vec!["x".to_owned(), "y".to_owned()])]
    );
}

#[test]
fn client_files_leave_out_minified_copies_and_vendored_folders() {
    let scratch = Scratch::new("files");
    for path in [
        "src/ai_intervention_agent/static/js/app.js",
        "src/ai_intervention_agent/static/js/app.min.js",
        "src/ai_intervention_agent/static/js/app.js.gz",
        "src/ai_intervention_agent/templates/web_ui.html",
        "packages/vscode/extension.ts",
        "packages/vscode/webview-ui.js",
        "packages/vscode/marked.min.js",
        "packages/vscode/node_modules/dep/index.js",
        "crates/aiia-ui/src/page/mod.rs",
        "crates/aiia-ui/loader/boot.js",
        "crates/aiia-ui-core/src/lib.rs",
        "crates/aiia-ui-core/tests/page.rs",
        "crates/ai-intervention-agent/src/mcp/server_info.rs",
    ] {
        scratch.write(path, "x");
    }
    let found: Vec<String> = client_files(&scratch.0)
        .iter()
        .map(|path| {
            path.strip_prefix(&scratch.0)
                .expect("under the root")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let mut expected = vec![
        "crates/aiia-ui-core/src/lib.rs",
        "crates/aiia-ui/loader/boot.js",
        "crates/aiia-ui/src/page/mod.rs",
        "packages/vscode/extension.ts",
        "packages/vscode/webview-ui.js",
        "src/ai_intervention_agent/static/js/app.js",
        "src/ai_intervention_agent/templates/web_ui.html",
    ];
    expected.sort_unstable();
    let mut found_sorted: Vec<&str> = found.iter().map(String::as_str).collect();
    found_sorted.sort_unstable();
    assert_eq!(found_sorted, expected);
}

#[test]
fn callers_of_finds_the_file_that_names_the_endpoint() {
    let scratch = Scratch::new("callers");
    scratch.write(
        "src/ai_intervention_agent/static/js/app.js",
        "fetch('/api/system/sse-stats')",
    );
    scratch.write(
        "src/ai_intervention_agent/static/js/other.js",
        "fetch('/api/system/health')",
    );
    scratch.write("packages/vscode/extension.ts", "'/api/system/sse-stats'");
    scratch.write(
        "crates/aiia-ui/src/poll.rs",
        "const STATS: &str = \"/api/system/sse-stats\";",
    );
    assert_eq!(
        callers_of("/api/system/sse-stats", &scratch.0),
        [
            "crates/aiia-ui/src/poll.rs",
            "packages/vscode/extension.ts",
            "src/ai_intervention_agent/static/js/app.js",
        ]
    );
    assert!(callers_of("/api/system/recent-logs", &scratch.0).is_empty());
}
