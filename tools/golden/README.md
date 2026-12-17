# Golden recorders

These scripts recorded what the Python product does. The files they wrote are in `contract/`. The Rust tests and `cargo xtask contract verify` read those files and need none of the scripts.

This branch holds no Python product and no script of the old page. The recorders import the Python package or read the old page scripts, so they run from a worktree of the tag `python-oracle-final`. Make one once and keep it:

```text
git worktree add /private/tmp/aiia-oracle python-oracle-final
export AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle
export AIIA_ORACLE_PYTHON=/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/python
```

`AIIA_ORACLE_PYTHON` is a Python that has the packages of the oracle. A worktree of the tag has no `.venv`, so use the one of the main checkout. Do not move or recreate the tag. The files in this folder stay as a record. The tag holds the code that they ran against.

## Scenarios and routes

`cargo xtask contract record [NAME...]`, `cargo xtask contract mcp-record [NAME...]` and `cargo xtask contract routes` run from this branch. They start the oracle from `AIIA_ORACLE_ROOT`. The oracle runs in that folder with `PYTHONPATH` set to its `src`, and it runs `tools/golden/serve.py` and `tools/golden/dump_routes.py` of that folder. Without the variable they stop and say what to run. `verify` and `mcp-verify` never start the oracle.

A recording writes the label `python oracle @ <commit>` into each golden. The commit is the last one that changed `src` in the oracle folder. A new recording of an unchanged scenario differs from the golden only in that label.

## The goldens of the page

Fourteen goldens hold the page that `GET /` answers: `pages_index_*` (eleven), `config_web_ui_static`, `system_host_ios_dismiss_page` and `webcore_method_not_allowed_page`. The oracle serves the old page, and the page changed on purpose, so the cutover recorded these from the Rust server with `cargo xtask contract record --rust NAME`. Each says `rust server` in `recorded_with`. Do not record them from the oracle.

They match only when the server holds a build of the page. Run `cargo xtask build-ui` before `cargo xtask contract verify`. Without a build `GET /` answers 503 and a plain page, the fourteen scenarios fail, and `verify` prints a note before the run. The versions in the page are normalized, so a new build does not change the goldens.

## The version of the program

A golden holds no version number. Where Python said `1.9.2` and where the Rust server says its own number, the file holds `<version>`. `record` replaces the version of the program that made the transcript: `1.9.2` for the oracle, the version of this workspace for `--rust`. `verify` does the same to the run of the server, so a release does not change the goldens. A server that answers with a stale number still differs, because only its own number becomes the placeholder. A test that reads a golden and compares it with a live answer calls `aiia_contract::fill_version` first.

A vector holds what the oracle made, so it keeps `1.9.2`. A replay whose answer names the version of the program reads the recorded number as the number of this build: `Replay::of_this_version()` for a table of answers and `aiia_contract::as_this_version` for a text. A vector whose recorder passes the version in as an input is not touched, because the Rust test passes the same input.

## Vectors

`tools/golden/vectors/*.py` write `contract/vectors/<name>.json.gz`. Run one from the worktree of the tag:

```text
cd "$AIIA_ORACLE_ROOT"
PYTHONPATH=src "$AIIA_ORACLE_PYTHON" tools/golden/vectors/<name>.py
```

The script writes below the folder that holds it, so the file lands in the worktree. Copy it to this branch when a vector must change. Files that start with an underscore are helpers.

## Page scripts

`tools/golden/js/*.mjs` ran the old page scripts in jsdom and wrote vectors. They need `jsdom` (see `tools/golden/js/_render_oracle.mjs`, `AIIA_NODE_ROOT`). Run them from the worktree of the tag with `node tools/golden/js/<name>.mjs`. The page scripts they read exist only there.

## Generators

`gen_casefold.py`, `gen_py_tables.py` and `gen_mcp_assets.py` wrote Rust tables and the text of the MCP handshake from the Python interpreter. Run one from the worktree of the tag as its header says. It writes below the worktree, so copy the files it wrote to this branch and run `cargo fmt --all`.

## The rest

| File | What it is |
| --- | --- |
| `serve.py` | Starts the Python Web UI for one scenario with its own state directory. |
| `dump_routes.py` | Writes the route table of the Python Web UI. |
| `ui_template_switch.py` | Proved that the template switch of the WebAssembly page was safe. Its vectors stay. |
| `mcp_client_check.py`, `mcp_client_roots.py`, `mcp_client_session.py` | Drove an MCP server with the official Python client. The Rust tests that used them are gone. |
