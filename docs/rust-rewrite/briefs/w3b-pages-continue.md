# Brief W3b: assets, pages and i18n, continuation

Slice name: `pages`. Branch: `rust-rewrite-pages` (already checked out in your worktree).

A previous worker took this slice and hit its 240 minute limit. It committed most of the work and left the recorded golden scenarios uncommitted, which the lead committed. You continue from the branch. Read `docs/rust-rewrite/briefs/w3-pages.md` first. It is still the full brief. This file says what is done and what is left.

## How to work (read this twice)

- Commit after every group of fixes. Never go more than 30 minutes without a commit. A worker that is killed at the time limit loses what is not committed.
- Finish the failing scenarios first, then the hand-off files. Do not start new polishing rounds before both are done.
- You have 300 minutes. The machine is busy, so a full `cargo test --workspace` can take several minutes.

## What exists on the branch

`crates/ai-intervention-agent/src/assets/` (embedded files, MIME rules, `br` and `gzip` negotiation, Werkzeug HTTP rules for conditional requests and ranges, the Flask URL map, template rendering), `src/i18n/` (catalogs, language choice, macOS plist reading), `src/web/routes/{pages,static_files}.rs`, the harness changes (`normalize_text`, compressed body decoding), vectors for i18n, HTTP rules and templates, `tests/static_routes.rs`, and 54 golden scenarios (`contract/scenarios/pages_*.json`, `static_*.json`) recorded from the Python server.

## What is left

1. Fifteen of the 54 scenarios fail on the Rust server. Run `cargo test -p ai-intervention-agent --test contract` to see them:
   `pages_index_ios_dismissed`, `pages_index_language_en`, `pages_index_language_unlisted`, `pages_index_language_zh_cn`, `pages_index_language_zh_tw`, `pages_index_rate_limit`, `pages_index_wrong_method`, `pages_index_zh_cn_ios_dismissed`, `pages_offline`, `static_conditional`, `static_head_options`, `static_missing`, `static_raw_paths`, `static_redirects`, `static_wrong_method`.
   Find the cause of each one and fix it. Known hints:
   - The language and `ios_dismissed` scenarios start the Python server with a config file that sets `web_ui.language` and the dismissed flag. The Rust server must read the same config file. The config loader (`ConfigHandle` filled from the file) is being finished by another worker, so for now read the file in the test server start-up path only if the harness can pass the settings in some other way (for example `AppState` built from a `Config` that the `web` subcommand loads with the existing `config/paths.rs` and `config/toml_engine.rs` parts). Look at how `Server::spawn` in `crates/aiia-contract/src/server.rs` starts the Rust binary and how the scenario sets up the config. If the only way is the full manager, list these scenarios in `contract/pending.txt` with the reason "needs the config loader", and cover the same behavior with unit tests that build the page from a `Config` value.
   - `pages_index_rate_limit`: the expected header shows `'nonce-'` where the Rust server writes `'nonce-<nonce>'`. This is a normalization difference of the harness for the header inside a limit sequence. Fix the normalizer so that both sides read the same.
   - `pages_index_wrong_method` and `static_wrong_method`: the answer of Flask to a wrong method has a content type. The web core worker owns the global error handlers, but the 405 body and header for your routes are yours if they come from the route rules. Decide from the golden file.
2. Anything in `contract/pending.txt` must have a one-line reason in a comment above it. A scenario that passes must not be listed.
3. Hand-off files: `docs/rust-rewrite/api/pages.md` (the map from every Python name in `static.py`, `i18n.py` and the `web_ui.py` page pieces to its Rust path, or "dropped" with a reason, like `docs/rust-rewrite/api/tasks.md`), `docs/rust-rewrite/decisions/pages.tsv` (use `tools/decide.sh` with `AIIA_SLICE=pages`; the worker kept one already, extend it), and the final report.
4. Run the whole checklist of "Done means" in the worker guide.

## Out of scope

The sign-in page and the 404 page (web core), SSE, any `/api/` route.
