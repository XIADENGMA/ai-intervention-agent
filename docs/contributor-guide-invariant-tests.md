# Contributor guide: Invariant tests

> **What this guide is.** Notes on the tests of this repo and on the guards that keep a property
> true when no behavior test would notice a break. Read this before you add a feature that must
> not rot quietly, before you delete a guard test, or when CI fails on a test that does not look
> like a runtime check.

> **What this guide is not.** A general testing tutorial. The commands for a day of work are in
> [`docs/workflow.md`](workflow.md).

> **简体中文版本**: [`contributor-guide-invariant-tests.zh-CN.md`](contributor-guide-invariant-tests.zh-CN.md).

## 1. What is an invariant test?

An **invariant test** asserts a property of the code or its artifacts that must stay true across
refactors. It does not only run the product and check an output. It is a contract on shape, wiring,
recorded answers, or docs.

Three examples the tree locks today:

- `xtask/src/e2e.rs` lists the end-to-end test files in `TARGETS`. A unit test there fails when the
  list and the `e2e_*.rs` files of `crates/ai-intervention-agent/tests/` differ, so a new story
  cannot be left out of `cargo xtask e2e`.
- `contract/golden/` holds the answer that the Python oracle gave to each recorded request.
  `cargo xtask contract verify` fails when the Rust binary answers with another status, header or
  body.
- `tests/test_i18n_locale_key_parity.py` fails when a locale lacks a key of `en.json`, holds another
  leaf type, or names other `{{placeholder}}` values. A missing key shows no error until a user
  switches to that language.

Five kinds of test run in this repo. Section 3 has one pattern for each.

| Kind | Run it with | Where it lives |
| --- | --- | --- |
| A. Rust test | `cargo test --workspace` | `#[cfg(test)]` modules in `crates/*/src/` and `xtask/src/`, and `crates/ai-intervention-agent/tests/` |
| B. Contract scenario | `cargo xtask contract verify`, `cargo xtask contract mcp-verify` | `contract/scenarios/`, `contract/mcp/`, `contract/golden/` |
| C. End-to-end story | `cargo xtask e2e` | `crates/ai-intervention-agent/tests/e2e_*.rs` |
| D. Browser script | `tools/browser/run-all.sh` | `tools/browser/` |
| E. Pytest guard | `uv run pytest -q` | `tests/` |

## 2. When to write one

Before you add a feature, ask:

1. **Does correctness depend on more than one file staying in sync?** If yes, plan a guard. If one
   module owns the truth, a behavior test may suffice.
2. **Would a reviewer reliably catch the rule?** Key parity between locale files often slips
   review. A positive bound on a config field usually does not.
3. **Will the feature outlive you?** Write the guard so the next contributor does not unwind the
   rule by accident.
4. **Is failure silent?** A key that is missing in one language and a stale `.min.css` copy of a
   stylesheet are silent. A crash at startup is loud, and the normal test run catches it.
5. **Is failure cost higher than test cost?** A half-hour guard often saves hours of debugging and
   user-visible outages.

## 3. Five recurring patterns

The tests of this repo fall into five kinds. Pick the closest fit and read an existing test before
you add another.

### Pattern A (Rust test)

**Use case:** the behavior or the structure of Rust code.

**Where it goes:**

- A `#[cfg(test)] mod tests` at the end of the file you change covers one function or one module.
- A file `crates/ai-intervention-agent/tests/<family>_<topic>.rs` covers an answer through the
  router, a process, or files on disk. Cargo builds each such file as its own test binary. A helper
  that several files share lives in a folder beside them, such as `tests/common/`, and the file
  loads it with `mod common;`.
- A file `vectors_<name>.rs` replays the inputs and outputs of one Python function that were
  recorded in `contract/vectors/`. The recorders in `tools/golden/vectors/` import the Python
  product, so they cannot run after the Python product is removed. The recordings stay.

**Example:** `the_list_of_targets_is_the_set_of_e2e_test_files` in `xtask/src/e2e.rs` locks a list
against a directory.

```rust
#[test]
fn the_list_of_targets_is_the_set_of_e2e_test_files() -> Result<()> {
    let layout = Layout::discover()?;
    let dir = layout.root.join("crates/ai-intervention-agent/tests");
    let mut on_disk: Vec<String> = fs::read_dir(&dir)
        .with_context(|| dir.display().to_string())?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .filter(|stem| stem.starts_with("e2e_"))
        .collect();
    on_disk.sort();
    assert_eq!(on_disk, TARGETS);
    Ok(())
}
```

Run one test with `cargo test -p xtask the_list_of_targets`, or one test file with
`cargo test -p ai-intervention-agent --test static_routes`.

### Pattern B (contract scenario)

**Use case:** the answer of an HTTP route or an MCP tool call is a contract, down to the status,
the headers and the body.

**Example:** `contract/scenarios/health.json` sends one request.

```json
{
  "name": "health",
  "about": "GET /api/health answers 200 with the status and the version.",
  "steps": [
    { "op": "request", "id": "health", "path": "/api/health" }
  ]
}
```

- `cargo xtask contract record health` runs the scenario against the Python oracle and writes the
  answers to `contract/golden/health.json`.
- `cargo xtask contract verify health` starts the Rust binary, sends the same requests and compares
  every answer with the golden. The words after `verify` pick the scenarios whose name contains
  one of them. `--verbose` also shows the differences of pending scenarios.
- MCP scenarios live in `contract/mcp/` and use `mcp-record` and `mcp-verify`.
- `contract/pending.txt` lists the scenarios that the Rust server may still fail. A scenario that
  passes must be removed from it.

`record` and `mcp-record` need the Python oracle, so they cannot run after the Python product is
removed. The recorded files stay as the contract. New behavior then needs a Rust test (pattern A)
or an end-to-end story (pattern C).

### Pattern C (end-to-end story)

**Use case:** the real binary on both sides. A client starts it, a test plays the user, and the
result must hold for the whole stack.

**Where it goes:** `e2e_session.rs`, `e2e_state.rs` and `e2e_stories.rs` in
`crates/ai-intervention-agent/tests/`, with the rig in `e2e_support/`.

- `e2e_session.rs` runs an MCP client against the binary, answers the tasks over HTTP, and compares
  each result with the golden of its `mcp_call_*` scenario.
- `e2e_state.rs` covers what a restart, a kill and an edit of the config file leave behind.
- `e2e_stories.rs` covers the start lock, the leases, an older Web UI and a Web UI that dies.
- Each story writes one line to a report. `cargo xtask e2e` prints the lines as a table with the
  result of each story (`pass`, `FAIL` or `skip`). A story skips when the machine cannot run it,
  and the note says why.
- The files hold `#![cfg(unix)]`, so they run on Unix only.
- A new `e2e_<topic>.rs` file must be added to `TARGETS` in `xtask/src/e2e.rs`. The test of
  pattern A fails when you forget.

`cargo test --workspace` runs these tests too. `cargo xtask e2e` builds the binary first, so a
build error does not look like a failing story.

```sh
cargo xtask e2e session --jobs 2
```

The words after `e2e` pick the tests whose name contains one of them. `--jobs` sets how many tests
of one file run at once (4 by default).

### Pattern D (browser script)

**Use case:** the page in a real browser: text, focus, theme, language, the service worker.

**Where it goes:** `tools/browser/`, one `.mjs` script for each slice of the page. A script prints
one line for each check, `[engine] row pass|FAIL  name (detail)`, and ends with `N of M checks pass`.

```sh
tools/browser/run-all.sh --engines chromium --only s11_story
```

`run-all.sh` runs every script in each engine, Chromium first and then WebKit, and prints one line
for each script. `--only` and `--skip` pick scripts by name. The script needs Playwright and the
built page. [`tools/ui-dev/README.md`](../tools/ui-dev/README.md) lists the prerequisites.

Every script except `s11_story.mjs` starts the Python oracle as the reference page, so those
scripts cannot run after the Python product is removed. The rewrite that starts the Rust server
instead is deferred.

### Pattern E (pytest guard)

**Use case:** a property of files that the Rust build does not read: the stylesheets, the page
template, the service worker, the locale files, the Markdown pages, the scripts and the VS Code
extension. `tests/` holds the guards for the files that stay.

**Examples:** `tests/test_i18n_locale_key_parity.py` compares the key sets, the leaf types and the
`{{placeholder}}` names of the locales. `tests/test_countdown_ring_has_no_dashoffset_transition_r889.py`
reads two stylesheets. `tests/test_docs_links_no_rot.py` follows the links of the Markdown pages.

```python
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
MAIN_CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"


def test_no_rule_transitions_the_ring_offset() -> None:
    css = MAIN_CSS.read_text(encoding="utf-8")
    assert "transition: stroke-dashoffset" not in css, (
        "The page writes stroke-dashoffset once a second. A transition on it makes the "
        "browser restyle the page many times a second. Transition the stroke color only."
    )
```

A substring check is the simplest guard. Move to a parser when comments or string literals cause
false hits, or when you must count real occurrences. Use `json` for JSON, `ast` for Python, and a
small rule parser for CSS, as the ring test does.

After you add or change a locale key, regenerate the pseudo locale:
`uv run python scripts/gen_pseudo_locale.py`.

## 4. Anti-patterns to avoid

- Do not duplicate a behavior test. If a runtime test already fails when the handler breaks, you do
  not need a guard that the handler exists.
- Do not lock a count that must grow without bound, such as the number of scenarios or tools. Use
  `>=` or a sane band when the set is meant to expand.
- Do not edit a golden file to silence a failure. A golden changes only when the contract changes
  on purpose, and the commit says why.
- Do not repeat the same scan in thirty tests. Scan once and share the result with a `OnceLock` in
  Rust, or a module-level constant or a fixture in pytest.
- Do not leave a guard without a module comment or a docstring that says what drift it prevents and
  how to fix a failure.
- Do not pull production-only data into a guard. Keep that in a script or in a dedicated job.

## 5. Workflow

1. Decide a guard is warranted (§2).
2. Pick the closest pattern (§3) and copy an existing test as a template.
3. Place the test. A Rust test goes into the file you change or into
   `crates/ai-intervention-agent/tests/<family>_<topic>.rs`. A pytest guard goes into
   `tests/test_<feature>_….py` beside related tests. Match the local naming of that folder.
4. Open with a module comment (`//!` in Rust, a docstring in Python): what drift you block, which
   files matter, how to fix a typical failure.
5. Run the new test alone first: `cargo test -p ai-intervention-agent --test <name>` or
   `uv run pytest path/to/test_file.py`. Then run the suite on a clean tree: `cargo test --workspace`
   or `uv run pytest -q`.
6. Break the rule on purpose once and confirm the message tells a contributor what to edit. Rewrite
   weak messages before you merge.
7. For Rust code, run `cargo fmt --all --check` and
   `cargo clippy --workspace --all-targets -- -D warnings`. CI runs both. CI also lints the page
   crates for wasm32 and builds the docs of the host and of wasm32 with warnings denied. `make ci`
   runs those three commands too, and [`workflow.md`](workflow.md) lists them.
8. Land the guard with the feature it protects and note the behavior in `CHANGELOG.md` if
   user-visible.

## 6. Invariant test map

This map samples families of guards. The tree holds many more. Search by topic name. Add a row only
when you introduce a new family or pattern.

### Rust and end-to-end checks

| Where | Locks |
| --- | --- |
| `xtask/src/e2e.rs` | The list of end-to-end targets equals the `e2e_*.rs` files. |
| `crates/ai-intervention-agent/tests/vectors_*.rs` | Each Rust function gives the recorded output for the recorded inputs. |
| `crates/ai-intervention-agent/tests/e2e_*.rs` | The binary as MCP server and as Web UI keeps its sessions, state and leases. |

### Contract replay

| Where | Locks |
| --- | --- |
| `contract/scenarios/` and `contract/golden/` | Each HTTP scenario gets the recorded answer from the Rust binary. |
| `contract/mcp/` | Each MCP scenario gets the recorded answer, and the tool list equals the recorded one. |

### Source and markup checks

| Test file | Locks |
| --- | --- |
| `tests/test_countdown_ring_has_no_dashoffset_transition_r889.py` | The countdown ring in the stylesheets transitions its stroke color and never its dash offset. |
| `tests/test_decorative_svgs_aria_hidden_invariant_r230.py` | Decorative SVGs in `web_ui.html` carry `aria-hidden="true"` and `focusable="false"`. |
| `tests/test_dialog_aria_compliance_invariant_r237.py` | Every `role="dialog"` modal carries the ARIA attributes of a dialog. |

### Locale parity

| Test file | Locks |
| --- | --- |
| `tests/test_feat_i18n_untranslated_keys_audit_r350.py` | Untranslated zh-CN strings stay under the configured ratio ceiling. |
| `tests/test_i18n_locale_key_parity.py` | Every Web UI locale and the VS Code mirror match `en.json` in keys, leaf types, and `{{placeholder}}` names. |
| `tests/test_i18n_pseudo_locale.py` | The pseudo locale is current, matches `en.json` in shape, wraps every string, and keeps `{{placeholder}}` names. |

### Docs facts

| Test file | Locks |
| --- | --- |
| `tests/test_documented_commands_and_endpoints_exist_r872.py` | Documented `npm run` scripts, HTTP routes, environment variables, and `localStorage` keys exist in the repo. |
| `tests/test_links_into_the_repo_resolve_r1091.py` | Absolute `github.com/.../blob/main/...` links point to real files and headings. |
| `tests/test_markdown_anchor_links_resolve_r910.py` | Intra-doc `#fragment` links resolve to heading slugs. |
| `tests/test_references_into_the_code_resolve_r1088.py` | Backtick repo paths in docs exist in the tree, and no page or comment cites a source line number. |
| `tests/test_docs_say_what_the_code_does.py` | Defaults, routes, steps, and commands that the docs state match the code. |
| `tests/test_the_screens_use_one_vocabulary.py` | No locale text uses a retired word, and `docs/product.md` and `docs/product.zh-CN.md` name the settings screens as they read. |

### Build artifacts

| Test file | Locks |
| --- | --- |
| `tests/test_static_precompress_production_invariant_r213.py` | Shipped static files have matching `.gz` and `.br` siblings. |
| `tests/test_build_artifact_freshness_matrix_invariant_r246.py` | Generator freshness hooks stay registered in the pre-commit config. |
| `tests/test_grafana_dashboard_invariant_r220.py` | The overview Grafana JSON uses only metric names that the server exposes, and keeps its layout rules. |

### Accessibility and contrast

| Test file | Locks |
| --- | --- |
| `tests/test_white_text_contrast_everywhere_r983.py` | White text on any opaque background meets WCAG AA (4.5:1) in both themes. |
| `tests/test_forced_colors_r1103.py` | Core UI remains usable under `forced-colors` media queries. |

### Meta (this guide)

| Test file | Locks |
| --- | --- |
| `tests/test_invariant_test_guide_catalogue_r227.py` | Catalog paths in this guide exist and match across languages. |
| `tests/test_feat_contributor_guide_bilingual_parity_r400.py` | English and Chinese guides keep section parity. |

## 7. Further reading

- [`docs/architecture.md`](architecture.md): components, queues, and extension boundaries.
- [`docs/workflow.md`](workflow.md): local checks, the page build, and the release steps.
- [`docs/release-recovery.md`](release-recovery.md) and
  [`docs/release-checklist.md`](release-checklist.md): release steps many guards automate.
- [`docs/configuration.md`](configuration.md): config files and environment variables.
- [`docs/i18n.md`](i18n.md): locale files, ICU messages, and pseudo-locale generation.
- [`docs/mcp_tools.md`](mcp_tools.md): MCP surface exposed to clients.
- [`docs/performance.md`](performance.md): startup time, memory, route times, and page size.
- [`docs/security/dependency-audit.md`](security/dependency-audit.md): third-party audit process.
- [`docs/troubleshooting.md`](troubleshooting.md): common failure modes and fixes.
