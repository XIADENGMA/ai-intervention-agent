# Golden recorders

These scripts recorded what the Python product does. The files they wrote are in `contract/`. The Rust tests and `cargo xtask contract verify` read those files and need none of the scripts.

This branch holds no Python product and no script of the old page. The recorders import the Python package or read the old page scripts, so they run from a worktree of the tag `python-oracle-final`. Make one once and keep it:

```text
git worktree add /private/tmp/aiia-oracle python-oracle-final
(cd /private/tmp/aiia-oracle && uv sync --frozen --no-install-project --no-dev)
export AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle
export AIIA_ORACLE_PYTHON=/private/tmp/aiia-oracle/.venv/bin/python
```

The `uv sync` line puts the packages of the old product (Flask, FastMCP and others) in `/private/tmp/aiia-oracle/.venv`, and `AIIA_ORACLE_PYTHON` names the Python of that environment. Do not use the `.venv` of this checkout: its lock file holds the development tools only, so `uv sync` here removes the packages of the oracle. Do not move or recreate the tag. The files in this folder stay as a record. The tag holds the code that they ran against.

## Scenarios and routes

`cargo xtask contract record [NAME...]`, `cargo xtask contract mcp-record [NAME...]` and `cargo xtask contract routes` run from this branch. They start the oracle from `AIIA_ORACLE_ROOT`. The oracle runs in that folder with `PYTHONPATH` set to its `src`, and it runs `tools/golden/serve.py` and `tools/golden/dump_routes.py` of that folder. Without the variable they stop and say what to run. `verify` and `mcp-verify` never start the oracle.

A recording writes the label `python oracle @ <commit>` into each golden. The commit is the last one that changed `src` in the oracle folder. A new recording of an unchanged scenario differs from the golden only in that label.

## The goldens of the page

Fourteen goldens hold the page that `GET /` answers: `pages_index_*` (eleven), `config_web_ui_static`, `system_host_ios_dismiss_page` and `webcore_method_not_allowed_page`. The oracle serves the old page, and the page changed on purpose, so the cutover recorded these from the Rust server with `cargo xtask contract record --rust NAME`. Each says `rust server` in `recorded_with`. Do not record them from the oracle.

They match only when the server holds a build of the page. Run `cargo xtask build-ui` before `cargo xtask contract verify`. Without a build `GET /` answers 503 and a plain page, the fourteen scenarios fail, and `verify` prints a note before the run. The versions in the page are normalized, so a new build does not change the goldens.

## The goldens of the offline page and of the worker

Since 2.0.1 the offline page (`/offline.html`) has a new look and plays an animation, and the worker script keeps that animation (`/static/lottie/overview.json`) next to the page, under the cache name `aiia-offline-v11`. The oracle serves the old files, so the seven goldens that hold their bytes were recorded from the Rust server with `cargo xtask contract record --rust`: `pages_offline`, `pages_offline_errors`, `static_raw_paths`, `static_root_files`, `static_conditional`, `routes_static_edges` and `webcore_wall_every_route`. Each says `rust server` in `recorded_with`. Do not record them from the oracle.

The vector `pages_templates` holds what Jinja2 makes of the new template. It was recorded in a second worktree of the tag (`git worktree add /private/tmp/aiia-oracle-rec python-oracle-final`) with the new `offline.html` copied over the old one, and every other part of the vector is the one that the oracle made before. Copy the page in that worktree only. In the worktree that the browser scripts use as the oracle, the old product would serve the new page, the page would ask for `/static/lottie/overview.json`, the old product has no such file, and J-01 would fail on the 404 in Chromium and WebKit. The browser scripts that compare the two servers (`s12_pages.mjs` J-01, `s8_notify.mjs` H-01 to H-03) know the difference: the words of the page, its title, its headers and its probes still have to be equal, and its markup does not. The worker script is a new text, so `s8_notify.mjs` compares only its status and headers with the old script. It reads what the script names (the cache and the list of the files that it keeps), checks that the cache holds the page and the animation, and checks that the kept copy has the bytes of the file that the server sends. It also takes the network away and looks at the offline page: it draws the animation from the kept copy, and it shows the still picture when the copy is gone.

The offline part of the vector was made again when `autofocus` left the button of the page (cache name `aiia-offline-v10`), and once more when the page gained its rules for a short screen and for text at twice the size (cache name `aiia-offline-v11`). The page has one variable, `csp_nonce`, so Jinja2 alone gives the bytes that Flask gives: `jinja2.Environment(autoescape=True).from_string(page).render(csp_nonce=nonce)`, with the nonces and the difference to the base page of `tools/golden/vectors/pages_templates.py`. Before it wrote anything, the check was that the old template rendered this way gives the committed offline part byte for byte, and that the writer of `tools/golden/vectors/_util.py` gives back the committed file. The other parts of the vector are untouched.

The vector `assets_files` is not edited either. The bytes of the worker are new in every spelling, and the package gained the animation (with its `.br` and `.gz` copies) after the recording, so the vector has no answer for it. The replay (`crates/ai-intervention-agent/tests/static_routes.rs`) compares only the headers of the worker and lists the three new files in `ADDED_FILES`. Three tests ask what the replay cannot: `the_compressed_copies_of_the_worker_decode_to_its_text`, `the_animation_of_the_offline_page_is_served_like_the_other_animations` and `the_offline_page_the_worker_and_the_files_name_the_same_animation`.

## The version of the program

A golden holds no version number. Where Python said `1.9.2` and where the Rust server says its own number, the file holds `<version>`. `record` replaces the version of the program that made the transcript: `1.9.2` for the oracle, the version of this workspace for `--rust`. `verify` does the same to the run of the server, so a release does not change the goldens. A server that answers with a stale number still differs, because only its own number becomes the placeholder. A test that reads a golden and compares it with a live answer calls `aiia_contract::fill_version` first.

A vector holds what the oracle made, so it keeps `1.9.2`. A replay whose answer names the version of the program reads the recorded number as the number of this build: `Replay::of_this_version()` for a table of answers and `aiia_contract::as_this_version` for a text. A vector whose recorder passes the version in as an input is not touched, because the Rust test passes the same input.

## The default texts of `[feedback]`

Since 2.0.1 the server has other defaults for `resubmit_prompt` and `prompt_suffix` than the oracle (`config.toml.default` and `FeedbackConfig::default()`). The oracle's were `请立即调用 interactive_feedback 工具` and `\n请积极调用 interactive_feedback 工具`. The goldens and vectors that carry a default were adapted in three ways, and each one keeps the check that the rest still equals the oracle:

- A text is edited. `uv run python tools/golden/retext_defaults.py --old-rev HEAD` (Python 3.11 or later, for `tomllib`) rewrites the two texts, the changed comment lines of the template and the digest of a verbatim copy of the template in the goldens of `contract/` and in the vectors that read the defaults of the server. It writes each text at the depth where it sits (a plain answer, a TOML line, a printed JSON object, the body of a route), and it stops when it finds a text in a form that it does not know. A second run does nothing. Run it with `--old-rev` set to the revision that holds the old template whenever a default changes again. One digest it cannot compute: `mcp_cli_print_config_legacy_jsonc` lists a copy that the migration edited after the copy. Take its numbers from `cargo xtask contract mcp-verify` after you check that the file grew by as much as the plain copy did.
- A hash is read through a view. `config_manager` records hashes of files and of configurations, and a hash cannot follow an edit of the text. Its vector is not edited. `OracleView` in `vectors_config_manager.rs` maps the default texts of this program, and the comments above their keys, back to the oracle's before it hashes, so the 476 scenarios still prove that the manager behaves as the oracle did. The oracle's template is the one in the corpus of the vector.
- A summary is computed. The limits of `mcp_settings` keep the length and the first and last two characters of a default. The tool computes them from the text.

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
