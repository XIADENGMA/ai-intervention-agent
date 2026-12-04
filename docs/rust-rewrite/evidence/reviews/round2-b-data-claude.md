## Verdict

I would sign off the second half of area B for the parts I exercised: notify, config, images, local image paths, i18n, skills, logging and the routes that use them. I found no P0, P1 or P2 defect in the product. In the runs against the Python oracle, the Rust server gave the same status, JSON, headers and final `config.toml` bytes. The exceptions are one key-order difference in dotted-key sections (F1, P3) and the D1-accepted JSON-number cases. The other three findings are test gaps shown by mutation (F2 to F4). Nothing I found blocks release. Two things limit my sign-off:
- I read the log sanitizer (14 hand-written matchers) but did not fuzz it against the Python regexes.
- I wrote the foreign Origin/Host run but did not execute it.

My command timestamps jump from 08:27 to 09:01 for reasons I cannot explain, and that gap used the time I had planned for both.

## Findings

| ID | Severity | Confidence | Where | What is wrong | How I know | Suggested fix |
|----|----------|------------|-------|---------------|------------|---------------|
| F1 | P3 | 80% | `config/toml_engine.rs` (save of a changed key written as a dotted key) | When `config.toml` writes a section with dotted keys (`notification.enabled = true`, `notification.bark_url = "..."`), a settings save changes `bark_url` in place. The oracle (tomlkit) moves the changed key to the end of the dotted group. Same values, other key order. | `w/toml_exp.py dotted`: same API answers. The unified diff of the two final files shows oracle `-notification.bark_url` after `bark_retract`, while Rust keeps it second. | Accept it (Rust order is arguably better) and record it in decisions.tsv, or move the key as tomlkit does. |
| F2 | P3 | 85% | `tests/local_images_races.rs:190` `a_link_is_not_followed`; product line `mcp/local_images/read.rs:76` | The test comment says it locks `O_NOFOLLOW`, but the test passes with the flag removed. The `real_path(real) == real` check after the open refuses the same link. No test fails if the flag goes. The product stays safe because the later checks refuse; I found no way past them. | Removed `libc::O_NOFOLLOW \|` at read.rs:76, then `cargo test -p ai-intervention-agent --test local_images_races` gave `test result: ok. 13 passed; 0 failed`. File restored with `git checkout --`. | Say in the comment that the real-path check is what the test locks, or add a `Disk` double whose `real_path` lies so only `O_NOFOLLOW` can refuse. |
| F3 | P3 | 85% | `notify/providers/bark.rs` `.redirect(reqwest::redirect::Policy::none())`; tests `gap_notify_bark_proxy`, `gap_notify_test_bark_route` | No test locks the "do not follow redirects" rule of the Bark client (oracle httpx follows none). A regression would pass CI. The product matches the oracle today. | Changed `Policy::none()` to `Policy::default()`. `--test gap_notify_bark_proxy` gave `8 passed; 0 failed` and `--test gap_notify_test_bark_route` gave `22 passed; 0 failed`. The `w/bark_exp.py` redirect case is SAME on the unmutated build. File restored. | Add a case with a local server that answers 302. Assert the redirect target is never requested and the answer equals the oracle's. |
| F4 | P3 | 80% | `config/files.rs:305` `temp.as_file().sync_all()`; `tests/config_atomic_write.rs:846` | No deterministic test locks the fsync before the rename. `hear(probe, Step::Sync, ..)` is a separate line from `sync_all()`, so deleting `sync_all()` leaves the order tests green. The one test that went red (`the_task_queue_temporary_file_keeps_its_hidden_prefix`) did so by timing: a thread polls the directory every 1 ms for a temp file during a 10 MiB write. The same race can fail it with no code change on a faster disk or a busy runner. | Deleted `sync_all()?`. `config_atomic_write` gave `24 passed; 1 failed` with `no temporary file was seen during a 10 MiB write` (config_atomic_write.rs:846). Unmutated: `25 passed`, and 6 of 6 reruns of that test passed. File restored. | Raise `Step::Sync` from a helper that also calls `sync_all`. Make the temp-file test deterministic with a probe hook at `Step::Write` instead of polling. |

## Verified fine

The harness is `/private/tmp/review-out/aw-job.OpO8QC/w/h.py`. It starts the oracle and the Rust server on free ports with isolated HOME and state. It replays the same steps on both and compares status, JSON (volatile keys scrubbed) and headers. Most scripts ran against `aiia-old`, a debug build from the commit before `627febb7`. `git show 627febb7` changes only lint refactors in `config/pyint.rs`, `i18n/plist.rs`, `web/json.rs` and `mcp/rpc/era.rs`. I re-ran only `hand_exp.py` and `race_exp.py` with a binary built at HEAD.

- **Hand edit of `config.toml` while the server runs:** comments, key order and unknown keys survive a settings save, and the edit is picked up by the 2 s poll. `python w/hand_exp.py` (HEAD binary) gave 11 steps SAME and `FILES SAME`.
- **Invalid TOML mid-run:** the last good config stays in force, the broken file is never overwritten, the API answer has `persisted: false`, the log says so, and the config reloads after the fix. Same run, same result. The oracle logs `已保留上一次成功加载的内存配置`; Rust logs the same line.
- **Editor against API stress:** 16 s, 21 editor appends racing about 40 `sound_volume` posts. `python w/race_exp.py` gave `missing: 0` editor lines lost on both servers, TOML parses, no leftover temp files, and file value equals memory value (80). The last acknowledged post is dropped on both sides because the changed file wins, as in the oracle.
- **Config text layouts, CRLF and BOM:** `python w/toml_exp.py <variant>` gave the same API answers and final files, except the dotted variant (F1). CRLF files are rewritten with LF on first save, as in the oracle.
- **Notification settings routes (29 settings, Python coercion of bools, ints and strings):** `python w/fuzz1.py` batches `notify_flags`, `notify_nums`, `notify_raw`, `notify_text` and `fb_bodies` gave the same status and JSON. Only D1 cases differ (NaN, Infinity and over-64-bit integers give 400 `invalid_json`).
- **Bark test route and sender against a local fake Bark server** (cases include a failing answer, a redirect and a bad 200): `python w/bark_exp.py` ran 20 cases with the same status and JSON as the oracle. The redirect is not followed. I only read the proxy rule (`.no_proxy()`) and saw it locked by `gap_notify_bark_proxy` (8 passed). I did not set a proxy env var in a run.
- **Local images** (`file://` URLs, allowed roots, symlinks): `python w/img_exp.py` gave the same results as the oracle. **Multipart submit and `GET /api/feedback`:** `python w/mp_exp.py` gave the same results.
- **Skills scan on a hostile tree:** `python w/skills_exp.py` (tree in `w/skilltree`) gave the same list as the oracle.
- **i18n language choice** from `Accept-Language` (including UTF-8 bytes) and the `lang_skills` fuzz batch: `python w/i18n_exp.py` and `python w/fuzz1.py lang_skills` gave the same results.
- **Three tests proven by mutation.** Each file was restored right after with `git checkout --`, and `git status --short` is empty now.
  - `config/files.rs:14` `OWNER_ONLY_FILE_MODE` 0o600 to 0o644: `cargo test -p ai-intervention-agent --test config_owner_only` gave `5 passed; 16 failed` (for example `a_new_file_is_created_owner_only_whatever_the_umask`).
  - `config/manager.rs:449` `if had_previous` to `if false && had_previous`: `--test gap_notify_self_test` gave `a_broken_file_leaves_the_last_good_settings_in_force ... FAILED` (gap_notify_self_test.rs:278).
    - The config targets `config_handle`, `config_unparseable_logs`, `config_watcher`, `config_web_ui_failure`, `config_exit_leaves_file_alone`, `config_manager_pause` and `notify_settings_routes` all stayed green under this mutation. Only the notify test locks the behavior.
    - With the mutated binary the Rust log said `先用默认配置运行` (defaults) instead of keeping the last good config.
  - `mcp/local_images/read.rs:148` identity re-check to `if false && current.identity != info.identity`: `--test local_images_races` gave `a_file_replaced_while_it_is_open_is_refused ... FAILED` (local_images_races.rs:97) and `12 passed; 1 failed`.

## Guesses

- `notify/inflight.rs` writes `notification_inflight.json` through a fixed temp name and renames it. Two writers at once could share the temp file. A failure is only logged at debug. I did not run two writers at once; callers may already serialize.
- The timing test in F4 may flake on other machines. I saw it pass 7 of 7 times unmutated here.
- F2 may be defense in depth rather than a gap that matters. I could not build a race that gets past the post-open `real_path` and identity checks.

## Not reviewed

- Token wall, SSE and the task model (assigned to another reviewer).
- Log sanitizer: I read the head of `logging/sanitize.rs` (14 matchers, markers) but ran no differential fuzz against the Python regexes.
- `w/origin_exp.py` (foreign Origin and DNS-rebinding Host on every POST route) is written but was never run.
- Windows behavior (replace retry loop, `file://C:` paths); I ran macOS only.
- The full i18n string catalogue, `xtask`, release and packaging, and the Python files under `tests/`.
- `cargo test --workspace` was not run, as the brief says. I ran only these targets: `config_owner_only`, `config_atomic_write`, `local_images_races`, `config_unparseable_logs`, `config_handle`, `gap_notify_test_bark_route`, `gap_notify_bark_proxy`, `config_watcher`, `config_web_ui_failure`, `config_exit_leaves_file_alone`, `config_manager_pause`, `config_first_run_fallback`, `notify_settings_routes`, `gap_notify_self_test`.

Everything is in `/private/tmp/review-out/aw-job.OpO8QC/`: `findings.md`, `out.md` (this report) and the scripts under `w/`.
