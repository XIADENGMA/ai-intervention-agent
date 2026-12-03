# E2E slice: API map

This page maps the end-to-end tests of the port. The lead, the other workers and anyone who adds a story read it. Python has no test of this kind, so no row has a Python name. The page lists each story, the test that holds it, how long it takes and what the stories found.

- Python: nothing is ported. The oracle is the behaviour of the Python project (`service_manager.py`, `web_ui_routes/`, `server_feedback.py`, `task_queue.py`) and the goldens in `contract/mcp/golden/`.
- Rust: `tests/e2e_session.rs`, `tests/e2e_stories.rs`, `tests/e2e_state.rs` and `tests/e2e_support/` (`mod.rs`, `events.rs`, `older.rs`), all below `crates/ai-intervention-agent/`. The runner is `xtask/src/e2e.rs`. One product file changed: `src/mcp/feedback.rs`, see "What the stories found".
- Test tooling in Python: `tools/golden/mcp_client_session.py` runs one session of the official client for the two Python client stories. It belongs to the oracle side and the product does not use it.
- Out of scope: the page in a browser (the `aiia-ui*` crates have their own tests), Windows, a real editor and a real desktop notification.

## What the tests prove

Every process of a story is the real binary (`CARGO_BIN_EXE_ai-intervention-agent`), as MCP server, as Web UI or as both. The clients are real too: `rmcp`, and the official Python `mcp` client from the oracle environment. The person is a test thread that finds each task over HTTP and answers it as the page does.

| PLAN criterion | What the tests show |
| --- | --- |
| 3. No Python at run time | Each process starts with a `PATH` that holds a fake `python` and a fake `python3` and nothing else. The fakes write a line to a file and exit 127. A test fails when the file is not empty at its end. |
| 4. A real MCP session | A client runs `initialize`, `tools/list`, `resources/read` and three calls (text, text with options, an image). The tool list equals the Python golden. Each result equals the golden of its `mcp_call_*` scenario. |
| 8. Several MCP processes, one Web UI | Two processes start one Web UI. A dead lock holder does not stop the next start. Leases keep the Web UI until the last one is gone. An older Web UI is replaced, or kept when a task is open. A Web UI that dies is started again. |

## How to run

```sh
cargo xtask e2e                  # builds the binary, runs the three files, prints a table
cargo xtask e2e killed_mcp       # only the tests whose name has this text
cargo xtask e2e --jobs 2         # fewer tests at once; the default is 4
cargo test -p ai-intervention-agent --test e2e_stories   # one file, plain cargo
```

`cargo test --workspace` runs the same files. `cargo xtask e2e` adds the build step, so that a build error does not look like a failing story, and the table.

| Variable | Effect |
| --- | --- |
| `AIIA_E2E_REPORT` | A file. Each test appends one line when it ends: id, result, milliseconds, title and note, between tabs. `cargo xtask e2e` sets it. |
| `AIIA_E2E_LOGS` | Any value. A test prints the logs of its room when it ends, also when it passed. |
| `AIIA_ORACLE_PYTHON` | The Python of the oracle environment. The two Python client stories run only when it can import the `mcp` client. Otherwise they print a note, pass and show `skip` in the table. |

A failed wait shows the tails of every log in the room: one file for each MCP process, and `logs/web_ui.log` for the Web UI that a process started.

## The rig

The rig is how criterion 3 is checked. `Room::env` builds the environment of a process from nothing, with `env_clear`.

| Variable | Value |
| --- | --- |
| `PATH` | The directory `rig-bin` of the room, and nothing else. It holds `python` and `python3`. |
| `HOME`, `TMPDIR` | `home` and `tmp` in the room. |
| `AI_INTERVENTION_AGENT_CONFIG_FILE` | `config.toml` in the room. It sets the host, the port, `http_max_retries = 0` and `log_level = "INFO"`. |
| `LANG`, `NO_COLOR`, `RUST_LOG` | `en_US.UTF-8`, `1`, and the filter of the test. |

No `PYTHONPATH`, no virtual environment and no `PYTHONHOME` reach a process. A fake writes `python <arguments>` to `python-calls.txt` and exits 127. `Room` checks the file when it drops, unless the test already panics, and fails the test with the lines that it holds. The Python client of the oracle is run by its absolute path as part of the test. It is not part of the product, and the binary under test still runs inside the rig.

The test `the_rig_is_the_whole_world_of_a_process_and_it_notices_a_python_call` proves what the other tests rely on. A shell with the environment of the room calls `python` and `python3`, finds both at 127, finds no `ls` on `PATH`, sees an exact `PATH` and none of the four Python variables, and sees the two lines in the file. The test then runs the check of the rig and expects it to panic, because the file holds two lines. A check that cannot fail would pass here and the test would fail.

## Stories

The id is what `cargo xtask e2e` prints. The seconds are the range of four runs on a busy computer (the load average was between 20 and 240) with four tests at once: one run of `cargo xtask e2e` and three runs of each file in a row.

| Id | Test | File | What it holds | Seconds |
| --- | --- | --- | --- | --- |
| `rig` | `the_rig_is_the_whole_world_of_a_process_and_it_notices_a_python_call` | `e2e_session` | The rig, as above. | 0.0 to 0.1 |
| `4-rmcp` | `rmcp_client_runs_the_session_against_the_rust_web_ui` | `e2e_session` | The session with the `rmcp` client and the handshake. | 1.4 to 1.8 |
| `4-rmcp-auto` | `rmcp_client_in_auto_mode_runs_the_same_session` | `e2e_session` | The same, with a client that asks `server/discover` first. The server answers it, the client leaves the handshake out, and the session runs in the 2026-07-28 era: the protocol is `2026-07-28`, every result adds `resultType` and the server description under `_meta`, and nothing else differs from the golden. | 1.2 to 1.6 |
| `4-python` | `python_client_runs_the_session_against_the_rust_web_ui` | `e2e_session` | The session with the official Python client. | 3.2 to 5.2 |
| `4-python-auto` | `python_client_in_auto_mode_runs_the_same_session` | `e2e_session` | The same, in the auto mode of that client: it reaches the 2026-07-28 era as above. | 3.1 to 4.9 |
| `8a` | `two_mcp_processes_that_start_at_once_start_one_web_ui` | `e2e_stories` | Two processes ask at once. One log has the start line, one Web UI process exists, the other process says that it runs. Both end with 0 and the Web UI ends after them. | 0.6 to 1.1 |
| `8b` | `a_start_lock_holder_that_dies_does_not_make_the_next_process_wait_the_whole_timeout` | `e2e_stories` | A process holds the start lock and hangs. A second one waits. After SIGKILL of the holder, the second goes on within 19 s, not after the 20 s timeout, and starts the only Web UI. | 3.0 to 3.4 |
| `8c` | `the_web_ui_stays_for_the_last_lease_and_ends_after_it` | `e2e_stories` | Two leases. The starter ends and the Web UI stays for at least 3 s. The guest ends last and the Web UI follows within 10 s and says why once. | 4.6 to 5.1 |
| `8d-replace` | `an_older_web_ui_without_a_task_is_replaced` | `e2e_stories` | A Web UI that says version 0.0.1 and has no task gets one `POST /api/close`, ends with 0, and the process starts the current one. | 1.3 to 1.8 |
| `8d-keep` | `an_older_web_ui_with_an_open_task_is_kept_and_used` | `e2e_stories` | The same Web UI with an open task gets no close and no new start. The process says why, takes a lease, and releases it at the end. The old Web UI and its task stay. | 0.5 to 0.9 |
| `8e` | `a_killed_mcp_process_loses_its_lease_and_the_web_ui_ends_by_itself` | `e2e_stories` | SIGKILL of the only MCP process. The Web UI stays at least 5 s and at least 25 s in all, then ends by itself and frees the port. | 42.3 to 42.6 |
| `8f` | `a_web_ui_that_dies_while_a_call_waits_is_started_again_with_the_task` | `e2e_stories` | SIGKILL of the Web UI while a call waits. The process starts a Web UI again after three refused connections. The same task is back from the snapshot, the lease is renewed, and the answer reaches the call. | 6.7 to 7.3 |
| `persist-restart` | `a_restart_brings_back_the_open_task_and_not_the_answered_one` | `e2e_state` | SIGTERM and a start on the same port and directory: the open task is listed, the answered one is not. With nothing open the file is deleted. | 0.8 to 1.1 |
| `persist-kill` | `a_kill_while_tasks_are_added_leaves_a_snapshot_that_the_next_start_reads` | `e2e_state` | Eight callers add a task at once and the third acknowledgement kills the Web UI with SIGKILL. The snapshot is a whole JSON file, every task that was acknowledged comes back, and a stray temporary file of a cut write is neither read nor touched. | 0.4 to 0.6 |
| `config-edit` | `an_edit_of_the_config_reaches_the_page_the_tasks_and_the_mcp_process` | `e2e_state` | One hand edit of `config.toml` while a call waits. An SSE client gets `config_changed`, the next page has the new language, the open task takes the new countdown and the MCP process puts the new suffix on the answer. A later write by the Web UI changes the one key and keeps the comment of the hand. | 7.3 to 7.8 |

The three files take 5 to 11 s, 7 s and 42 s. A whole `cargo xtask e2e` is 54 to 80 s of test time, with the build on top. Nine copies of the three files at once took the same time as one copy.

How the stories avoid a wait without an event:

- `until` polls a probe every 100 ms and fails at a deadline with the logs of the room. `LONG` is 90 s. A process that must end after a signal gets `STOP_LIMIT`, 30 s.
- A route that limits the requests gets `until_every` with `GENTLE_POLL`, 250 ms. The list of tasks allows 300 requests a minute for each client.
- A thing that must not happen is checked with `stays_true_for`, a window that ends.
- Each other sleep is the period of a loop with a deadline: `Mcp::wait`, `WebProc::wait`, `WebProc::wait_serving`, the answerer and the watcher of the front. The one exception is in `in_the_room`. It runs a shell again, at most 20 times, when a fake was busy (`ETXTBSY`).

## Helpers

All of these are in `tests/e2e_support/mod.rs` unless the row says otherwise. Each file that uses them starts with `mod e2e_support;`.

| Item | What it is |
| --- | --- |
| `Room::new(id, title)` | A temporary state directory, `home`, `tmp`, a free port, a config and a rig. `id` and `title` name the story in the table. |
| `Room::skip(why)` | Says why the test cannot run here. The test returns and the table shows `skip`. |
| `Room::env`, `Room::command` | The environment of a process of the room, and the binary with it. |
| `Room::edit_config(&[(old, new)])` | Edits `config.toml` as a person does, and moves the modification time 10 s ahead so that a watcher sees it. |
| `Room::get_json`, `post_json`, `get_text`, `health`, `tasks`, `open_task`, `wait_for_task`, `wait_for_web_ui`, `wait_for_silence` | The person's side over HTTP. `None` means that nothing answered. |
| `Room::create_task`, `answer`, `answer_in_background` | Post a task and answer one. `Answer::text` is a form, `Answer::from_step` builds the form and the files that an oracle step recorded. The background form answers a list of prompts in the order they appear. |
| `Room::lease_call("lease" or "lease/release", holder)` | What another MCP process would send. |
| `Room::snapshot`, `snapshot_path`, `start_lock_path`, `logs` | Files of the room. |
| `Mcp::start(room, name, filter)` | The binary as an MCP server with piped input. Its log is `<name>.log`. Methods: `handshake`, `ask`, `open_and_ask`, `answer_text`, `response`, `end_input`, `wait`, `kill_hard`, `count`, `log_text`, `started_web_ui_pids`. |
| `WebProc::start(room, label, port, extra)` | The binary as `web` on a port, with a log. Methods: `wait_serving`, `signal`, `wait`, `kill_hard`, `pid`. |
| `events::EventStream::open(port)` | An SSE client. `wait_for(name, within, logs)` and `drain(name)`. |
| `older::OlderFace::start(port, behind, version)` | A front on `port` that sends every request to the Web UI on `behind` and writes `version` in `/api/health`. `requests()` and `count(request)` say what the process sent. |
| `Rig::fake_tool(name, body)` | A fake of a tool that a test needs on `PATH`, for an editor for example. No story needs one. |
| `until`, `until_every`, `stays_true_for` | The waits. |
| `send_signal`, `is_alive`, `port_open`, `free_port`, `binary` | Small helpers. |

A new story is a test like this one:

```rust
mod e2e_support;
use e2e_support::{ANSWER, Answer, INFO, LONG, Mcp, Room, STOP_LIMIT};

#[test]
fn a_new_story() {
    let room = Room::new("9z", "what the story holds, in one line");
    let mut mcp = Mcp::start(&room, "one", INFO);
    mcp.open_and_ask("A question");
    let answers =
        room.answer_in_background(vec![("A question".to_owned(), Answer::text(ANSWER))]);
    assert!(mcp.answer_text(LONG).contains(ANSWER), "{}", room.logs());
    answers.finish();
    mcp.end_input();
    assert_eq!(mcp.wait(LONG).code(), Some(0), "{}", room.logs());
    room.wait_for_silence(STOP_LIMIT);
}
```

A new file whose name starts with `e2e_` goes into `TARGETS` in `xtask/src/e2e.rs`. A test of that module fails when the list and the directory differ.

## How the older Web UI is made

No older build of the Rust Web UI exists, and the version is in the binary. The stories of 8d start the current binary as a Web UI on a spare port. `OlderFace` listens on the port of the room and sends every request to it, except that `/api/health` says `version` 0.0.1. The manager sees an older Web UI, and the process behind it is as real as the Python one would be: `POST /api/close` ends it with 0.

## How story 8b holds the start lock

Python takes the start lock first and opens the log file of the Web UI after it. Story 8b uses that order. It makes `logs/web_ui.log` a FIFO that nobody reads, so the first process hangs on the open with the lock held. A second process waits for the lock. The story then swaps the FIFO for a plain file, kills the holder with SIGKILL and measures how long the second one needs.

## Rules broken on purpose

A story that cannot fail proves nothing. Each row is a change that breaks one rule of the product, of the rig or of the runner. The change went into a clean tree, the tests of the row ran, and the change was taken out again. The tests of the row passed before, and the tree was clean after. The changes are not in the repository.

| Rule | The change | Failed | How it failed |
| --- | --- | --- | --- |
| The rig has a `python3` | `Rig::new` makes `python` only | `rig` | The file of calls holds one line, not two. |
| The rig is the whole `PATH` | `Room::env` adds `:/usr/bin:/bin` | `rig` | `ls` is found on `PATH`. |
| The product calls no Python | `main` runs `python3 --probe` | `4-rmcp`, `8a` | "a process of the test called Python, and the product has none". |
| The tool list is the golden | `readOnlyHint` is `true` in `mcp/handshake/tool.json` | `4-rmcp`, `4-python` | "the tool list differs from the golden of the oracle". |
| The answer with options | The options line of `mcp/response.rs` has a space where the oracle has a newline | `4-rmcp`, `4-python` | "the result of mcp_call_text_and_options". |
| The image in the answer | `ContentBlock::to_wire_value` adds a character to `data` | `4-rmcp`, `4-python` | "the result of mcp_call_image". |
| One start under the start lock | `try_lock` says it got the lock while another process holds it | `8a`, `8b` | Two start lines, and the waiter never goes on. |
| An older Web UI is replaced | `is_older_than` compares the other way | `8d-replace`, `8d-keep` | No close for the old one, and the process does not say why it keeps it. |
| A Web UI with an open task is kept | `no_task_in` is always true | `8d-keep` | One `POST /api/close` where none belongs. |
| The queue writes a snapshot | `persist` returns before it writes | `persist-restart`, `persist-kill` | No snapshot file. |
| The config file keeps its comments | `save_toml_with_comments` ignores the old text | `config-edit` | "only the value of the key changed". |
| Feedback settings at answer time | `mcp/feedback.rs` reads them before the wait, as in the first run | `config-edit` | The answer lacks the suffix of the edit. |
| A config change is announced | `ChangedEvent::emit` returns at once | `config-edit` | "no config_changed event in 90s". |
| A Web UI without leases ends | `exit_if_unused` never exits | `8c`, `8e` | "a Web UI still listens on port" and "the Web UI never ended by itself". |
| A dead Web UI is started again | `WEB_UI_REVIVE_MAX` is 0 | `8f` | "the manager did not start the Web UI again". |
| A failed story fails the run | `verdict` in `xtask/src/e2e.rs` ignores a failed story | the unit test of `verdict` | The error does not name the story. |
| Every e2e file runs | `TARGETS` in `xtask/src/e2e.rs` lacks `e2e_state` | the unit test of `TARGETS` | The list and the directory differ. |

## Checks by hand

- `otool -L target/debug/ai-intervention-agent` lists eight system libraries and none is Python. `strings` finds no `libpython` and no `Python.framework` in the binary.
- `AIIA_ORACLE_PYTHON=/usr/bin/python3` has no `mcp` package. The two Python client stories then end in 0.1 s, pass, and show `skip` in the report with the reason.
- The binary runs as an MCP server with a `PATH` that holds an empty directory. It answers `initialize` and `resources/read`, and the `platform` field of the info reads `  ()`. With `PATH=/usr/bin:/bin` it reads `Darwin 27.2.0 (arm64)`.

## What the stories found

Differences from Python that a story or the rig showed:

- The MCP process read the feedback settings once, when it posted the task, and used them for the suffix and for the sentence to resubmit when the answer came. Python reads them again when the answer comes. A person who edits `config.toml` while a call waits got the old suffix from the Rust process. Story `config-edit` showed it. The fix is in `src/mcp/feedback.rs` (commit `0456a83b`), with a test in `tests/mcp_feedback_flow.rs`. The row "Feedback settings at answer time" above puts the old code back and fails the story.
- The MCP process finds the platform with `uname` and Python does not. The rig showed it, see the open questions.

No difference between the Rust Web UI and the Python one showed in these stories. The scenarios and the vectors of the other slices compare their routes and their state machines with Python.

Flakes found and fixed in the tests:

- Story 8f read the snapshot once, right after the task showed in the list. The queue lists a task a moment before it writes the file, and the Python queue does the same (`add_task` persists after it drops the lock). A run on a very busy computer failed on it. The story now waits for the file with a deadline.

After the fix the three files passed together (15 of 15), and then three times in a row each, without a failure.

## Quirks that the stories rely on

These are copied from Python, so a story that looks wrong may not be.

- The Web UI ties the countdown of the tasks to the config when the first `GET /api/config` arrives. An edit before that request does not change the open tasks. Story `config-edit` asks for the config first, as the page does.
- A start that cannot get the start lock in 20 s goes on with the start. It does not stop. Story 8b only shows that a dead holder is not waited for.
- A lease lasts 30 s after its last renewal. The Web UI waits 10 s more and checks every 2 s. A killed MCP process leaves its Web UI for about 40 s, which is why story 8e takes 42 s. The constants are not settings.
- A Web UI that an MCP process started with `--exit-when-unused` ends when the last lease goes. A Web UI that a person started by hand does not.
- The queue lists a task a moment before it writes the snapshot. The acknowledgement of `POST /api/tasks` comes after the file.
- An answered task is not in the snapshot, so a restart drops it. While the process lives, the answered task stays in the list for more than 10 s, until a cleanup round removes it. The rounds come every 5 s.

## Open questions

- `spawn::CHILD_ENCODING` still sets `PYTHONIOENCODING` for the Web UI child. It is a Python leftover and harmless. `service_python_peer.rs` uses the same spawn code with a Python Web UI, so it stays until the Python baseline goes.
- `mcp/server_info.rs` finds the platform by running `uname` through `PATH`. With a `PATH` that has no `uname`, as in the rig, the `platform` field of `aiia://server/info` reads `  ()` and the resource still answers. Python asks the system without a process. The module belongs to the MCP slice, so it is left as it is.
- `free_port` binds port 0 and lets the port go, so another process could take it before the test uses it. The other tests of the repository do the same. No story has failed on it.
- Story 8e takes 42 s. The lease constants are not settings, so the story cannot be made shorter without a change in `web/routes/lease.rs`.
- The branch `rust-rewrite` has moved on since the last merge into this branch (merge base `971a8d86`, tip `85b0e0d9`). This branch does not merge it. Its diff stays inside the slice, so the lead can merge it as it is.
