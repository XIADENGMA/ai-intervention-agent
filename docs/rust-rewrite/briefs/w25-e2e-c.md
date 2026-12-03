# Brief W25-c: end-to-end tests of the one binary (second run)

Slice name: `e2e`. Branch: `rust-rewrite-e2e`. Read `docs/rust-rewrite/worker-guide.md` first.

## Where the last run ended

The first run ended on its 150-minute limit and wrote no report. The tree holds its work (`git log --format='%h %s' rust-rewrite..HEAD`):

- the rig without Python and the session of criterion 4 (`tests/e2e_session.rs`, `tests/e2e_support/mod.rs`, `older.rs`, `tools/golden/mcp_client_session.py`);
- the stories of criterion 8 (`tests/e2e_stories.rs`);
- persistence over a restart and the config edit (`tests/e2e_state.rs`, `tests/e2e_support/events.rs`);
- `cargo xtask e2e` (`xtask/src/e2e.rs`);
- a fix in `mcp/feedback.rs` (the feedback settings are read when the answer comes) with a test;
- the WIP commit holds five small edits of the product code that the run left uncommitted: `service/client.rs`, `service/start_lock.rs`, `tasks/queue.rs`, `web/config_sync.rs` and `web/routes/lease.rs`. Look at `git show --stat HEAD~1`, read each hunk, and keep it only with a test or a reason that you write in the decision log; revert a hunk that is a probe edit.

No story has been run end to end with the whole set, and no one wrote `docs/rust-rewrite/api/e2e.md`.

## What to do now

1. `cargo check --all-targets -p ai-intervention-agent` and `cargo clippy -p xtask -p ai-intervention-agent --all-targets -- -D warnings`.
2. `cargo xtask e2e`. Every story must pass or say why it cannot run here. Fix test code first. A failing story that shows a real difference from Python is a finding: fix the Rust code in the owner's module with a small change and a test, or list it under Open questions with the story that shows it.
3. Run each e2e test file three times in a row (`cargo test -p ai-intervention-agent --test e2e_stories` and the others). A test that fails once in three is a flake: find its cause (a wait without an event, a fixed port, a shared directory) and fix it.
4. Check the no-Python rig for real: put a `python3` that records its call in the `PATH` of one process and see that nothing calls it (the tests do this; read the assertion and confirm it can fail).
5. Write `docs/rust-rewrite/api/e2e.md`: each story, the test that holds it, how long it takes, and each difference from Python that a story showed.
6. Add the decision rows to `docs/rust-rewrite/decisions.tsv`.

The rules, the scope and the report of the first brief stay. Its text follows.

---


Slice name: `e2e`. Branch: `rust-rewrite-e2e`. Read `docs/rust-rewrite/worker-guide.md` first.

## Goal

Prove the completion criteria 3, 4 and 8 of `docs/rust-rewrite/PLAN.md` with the real binary and real clients, and with no Python in the picture.

- Criterion 3: the binary needs no Python at run time.
- Criterion 4: a real MCP client completes `initialize`, `tools/list`, `resources/read` and `tools/call interactive_feedback`, and gets the answer of a person.
- Criterion 8: two or more MCP processes share one Web UI. The leases, the start lock, the end of the Web UI when the last lease is gone, and the replacement of an older Web UI work in integration tests.

Today the tests of this kind still use the Python Web UI as the other party. Your job is to run the same stories with the Rust Web UI on both sides, and to add the stories that no test tells yet.

## What exists

- `crates/ai-intervention-agent/tests/service_real.rs`: real MCP servers that start, attach to and replace a Web UI. It answers the tasks over HTTP, as a person does in the page. Read its helpers (`Room`, `Mcp`, `answer_tasks`).
- `tests/mcp_real_client.rs`: the `rmcp` client and the official Python client against the binary. The Web UI there is the Python oracle (`tests/oracle_peer`). Switch it, or add a twin, with the Rust Web UI.
- `tests/service_python_peer.rs`: the manager against the Python Web UI. Add a twin against the Rust Web UI where the story is the same. Keep the Python tests as long as the baseline exists.
- `tests/service_start_lock.rs`, `tests/web_process.rs`, `tests/web_lease_routes.rs`, `tests/mcp_exit_*.rs`: the start lock, the Web UI process and the exit paths.
- `crates/aiia-contract`: the scenario harness and its server and MCP drivers.
- `docs/rust-rewrite/api/service-client.md`, `service-web.md` and `mcp.md`: what each side promises.

## What to build

1. A `no Python` rig. Every e2e test starts its processes with a `PATH` that holds only a temporary directory. That directory has two executables named `python` and `python3`. Each one writes a line to a file and exits with 127. After the test, the file must be empty. The processes also get no `PYTHONPATH` and no virtual environment. Name the rig once and use it in every test of this brief. A test that needs a tool from `PATH` (an editor to open the config file, for example) puts a fake of that tool in the directory and says so.
2. The session of criterion 4 with the `rmcp` client and with the official Python client, each against the binary with the Rust Web UI. The tool list (names, descriptions, input schemas, annotations) must equal the golden of the Python server (`contract/mcp/golden/mcp_tools_list.json`). A task is answered over HTTP with text, with options and with an image. The result holds the text, the image and the chosen options as the golden of `mcp_call_*` says. The Python client may run only when `AIIA_ORACLE_PYTHON` has the `mcp` package. Then the test prints a note and passes, as the present test does.
3. The stories of criterion 8, with the real binary for the MCP process and for the Web UI:
   - two MCP processes start at the same moment and one Web UI starts (the start lock);
   - the process that holds the start lock dies with SIGKILL, and the next one goes on without waiting for the whole timeout;
   - both processes hold a lease, one ends, and the Web UI stays; the second ends, and the Web UI ends after its grace time (`--exit-when-unused`);
   - an older Web UI without a task is replaced; an older Web UI with an open task is kept, and the new process attaches to it;
   - the MCP process dies with SIGKILL and its lease expires, so the Web UI ends by itself after the lease time;
   - the Web UI process dies while a call waits, and the manager starts it again (the revival rule in `service-client.md`).
4. Persistence across a restart. A task is created over HTTP. The Web UI gets SIGTERM, starts again on the same port and state directory, and the task is listed. An answered task keeps its answer. A SIGKILL between two writes leaves a file that the next start reads (Python's rule: see `api/tasks.md`).
5. Config in the whole stack. Edit `config.toml` while a Web UI and an MCP process run. The `config_changed` event reaches an SSE client. A new `web_ui.language` shows in the next page. The comments and the order of the file stay as they were.
6. `cargo xtask e2e`: build the binary, then run the e2e tests with the rig and print a table of the stories with pass or fail. `cargo test --workspace` must still pass without it, so an e2e test that needs a built binary uses `CARGO_BIN_EXE_ai-intervention-agent`.

## Rules

- Every test owns its state directory, its home, its temp directory and its ports (see `Room` in `service_real.rs`). No test uses a fixed port.
- A wait has a deadline and a message that shows the logs of every process. No `sleep` stands in for an event.
- A test that cannot run in this environment (no network, no Python `mcp` package) says so and passes. A test that fails must show why.
- Do not edit the Python baseline. Do not weaken a test that exists. If an existing test is wrong, say why in the decision log.
- When a story fails because the Rust code is wrong, fix the Rust code in the owner's module with a small change and a test, and name it in the report. If the fix is large, stop and put it under Open questions.

## Out of scope

Real browsers (the parity runs do that). Packaging and release.

## Report

List each story with the test that holds it and the time it takes. Name each difference between the Rust Web UI and the Python Web UI that a story showed. Write `docs/rust-rewrite/api/e2e.md` in the form of the other maps.
