# Brief CUT-OPEN-B: close the open rows of half B

Slice name: `cutover-open-b`. Branch: `rust-rewrite-cutover-open-b`. The second job of this kind is `cutover-open-a` (half A). It runs at the same time in another worktree and touches other files.

The tests jobs `cutover-tests-a` and `cutover-tests-b` are merged. Their records `docs/rust-rewrite/cutover/tests-done-a.tsv` and `tests-done-b.tsv` hold rows with the action `open`. An open row is a Python test file that stays in `tests/` because the Rust side lacks a lock for what it checks, or because the file reads something that is gone. Five rows are open in half B. This job closes all five.

## The five rows

Each row says what is missing. Read the Python test in full (`git show python-oracle-final:tests/<file>` shows the original; the file in your tree may already be cut), then read the evidence it names and the Rust code that does the work.

1. `tests/test_notification_inflight_load_no_exists_r511.py`. The file imports the removed `notification_manager`. `inflight.rs` (the in-flight file of the notifier, under `crates/ai-intervention-agent/src/notify/`) has no test for a file that cannot be read: `load` answers an empty list and one warning. The vector `notify_manager` does not play an unreadable file.
2. `tests/test_notification_inflight_real_directory_r794.py`. The file imports the removed `notification_manager` and the config manager. The life of the in-flight file is in the vector `notify_manager`, but nothing locks where the file goes (which directory) or that an unwritable directory never hurts a send.
3. `tests/test_server_info_process_block_r60.py`. The file imports the removed server module. The golden of `mcp:mcp_resources_read_info` normalizes the whole `process` block to `<runtime>`, so `pid`, `thread_count`, the CPU seconds and `open_fds` are not recorded. The Rust unit test checks only `peak_rss_bytes`. The Rust code reads `/proc` on Linux and has fixed fallbacks elsewhere (the decision `thread_count and open_fds stay /proc based: accepted` is in `docs/rust-rewrite/decisions.tsv`). Lock what can be locked on every platform (keys, types, the pid of the process, non-negative CPU seconds that do not go back) and the Linux numbers behind `cfg(target_os = "linux")`.
4. `tests/test_unusable_blocked_ips_fails_closed_r920.py`. The file imports the removed `web_ui_validators` and the removed `test_unreadable_network_security_fails_closed_r915`. The list shapes and the fail-closed answer are locked by vectors and scenarios. Not locked: the ERROR line of an unusable list, which names the file, the key and the positions and never the content, and the flows over list entries. Find the Rust code that writes that line and lock the text, the level and the rule that no entry of the list appears in it.
5. `tests/test_web_ui_exits_by_itself.py`. The file imports the removed `service_manager`. Six of its seven cases are locked in Rust. The SIGINT case fails on Rust by design: a Web UI that inherited an ignored SIGINT keeps running in Python, and tokio replaces an inherited ignore, so the Rust one stops. The crates deny `unsafe`, so the disposition cannot be read with `sigaction`. Check that this is true. When it is, accept the difference: write it into the decision log and into the report under "Deviations", name the six locked cases with their evidence, and remove the file. When the disposition can be kept in safe Rust on macOS and Linux, keep it and lock it with a test.

## What the record wants

For each row, one of these outcomes, written into `docs/rust-rewrite/cutover/tests-done-b.tsv` (the row is changed in place; the columns are `file`, `action`, `reason`, `cases_after`):

- `removed`: the Rust side now locks every case that matters, and the reason names the evidence (`rust:PATH`, `vector:NAME`, `scenario:NAME`, `mcp:NAME`) or the rule (`n/a: ...`).
- `rewritten` or `split`: the Python file stays with a new subject, and the reason says what it checked before and what it checks now.
- `open`: only when a case needs a decision that is not yours. Say what the decision is. An open row is the last resort.

Never weaken an assertion to make a test pass. A test that fails for a reason you cannot explain stays failing and stays open.

## Proof of each new lock

For every new Rust test, vector case or scenario, break the rule it locks on purpose (change the number, the word or the branch in the code), run the test and see it fail, then restore the file with `git checkout -- <file>`. A lock that you did not see fail is not counted. Write the list of mutations in your decision log.

## Files you may change

`tests/` files of your five rows, new Rust tests under `crates/*/tests/`, unit tests in Rust modules, new scenarios, goldens and vectors under `contract/` and `tools/golden/` (record from the oracle: `AIIA_ORACLE_ROOT` and `AIIA_ORACLE_PYTHON`), `docs/rust-rewrite/cutover/tests-done-b.tsv`, your decision log.

Do not change `pyproject.toml`, `uv.lock`, `tests/conftest.py`, `tests/data/**`, `.pre-commit-config.yaml`, `.github/**`, `Makefile`, `xtask/**`, the product code of the server crates (a bug that a new test finds goes into your report, with the test that shows it; fix it only when the fix is a few lines and the test proves it), or anything of half A.

## The ty hook

The pre-commit hook `ty-check` runs `ty check .` over the whole repository. It cannot pass until the jobs `cutover-open-a` and `cutover-pymeta` land, because open files of both halves and `tests/conftest.py` still import the removed package. Commit with `SKIP=ty-check git commit ...`. That skips this one hook. It is not `--no-verify`, and every other hook must pass. Before each commit run `ty check <each .py file you changed>` with `/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/ty` and make sure it prints no diagnostic for those files.

## Prove it

- `python3 tools/cutover/tests_done.py --half b` exits 0, and `python3 tools/cutover/check_evidence.py` exits 0.
- Every Python file of half B that remains passes: `"$AIIA_ORACLE_PYTHON" -m pytest -q -n 4 --dist=loadfile -p no:cacheprovider tests/test_[n-z]*.py`.
- `cargo fmt --all -- --check`, `cargo clippy -p <each crate you touched> --all-targets -- -D warnings`, and the new Rust tests pass.
- `git status` is clean after your last commit.

## Limits

Commit in small verified units, at least every 45 minutes. Never `git push`, never switch branches, never run `uv sync`, do not bump the version, never `git commit --no-verify`. Log each choice that is not obvious with `AIIA_SLICE=cutover-open-b tools/decide.sh`. Stop within 120 minutes: commit, then write the report, even if a row is still open.

## Report

Goal, each row with its outcome and the evidence, each new lock with its mutation, the deviations, the pytest result of the half before and after, findings about the product code or about files you do not own, the branch and the last commit. Under 60 lines.
