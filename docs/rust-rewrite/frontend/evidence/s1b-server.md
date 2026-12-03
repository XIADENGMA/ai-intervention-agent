# Evidence: s1b-server

Every command ran in the worktree of the slice, with the environment of the worker guide (`CARGO_TARGET_DIR=/private/tmp/aiia-target-s1b-server`, `AIIA_SLICE=s1b-server`, `AIIA_ORACLE_PYTHON` set). Python tools ran from the worktree root with `PYTHONPATH=src`. Output is copied from the terminal. Byte counts are those of the run.

## 1. The template switch

`ui_template_switch.py check` cuts the old template in memory and refuses a template that already holds the switch. It ran before `apply`.

```text
$ PYTHONPATH=src python tools/golden/ui_template_switch.py check
             old:   100552 bytes
       old again:   100552 bytes
 cut, flag unset:   100552 bytes
 cut, flag false:   100552 bytes
  cut, flag true:    97437 bytes
ok: with the flag off the page is the old page, byte for byte
```

`apply` then wrote the file. The change is seven insertions and six deletions, and it is what the script cuts.

```text
$ PYTHONPATH=src python tools/golden/ui_template_switch.py apply src/ai_intervention_agent/templates/web_ui.html
$ git diff --stat
 src/ai_intervention_agent/templates/web_ui.html | 13 +++++++------
 1 file changed, 7 insertions(+), 6 deletions(-)
```

Two more proofs that the Python page did not change. The first renders the template of `HEAD` and the applied file through one Flask app, in a throwaway script outside the repository. The second records the thirteen `pages_` scenarios again on the Python oracle with the applied template. A changed byte would show as a changed golden file.

```text
      HEAD template, flag unset: 100552 bytes
           applied, file as loaded: 100552 bytes
               applied, flag unset: 100552 bytes
               applied, flag false: 100552 bytes
                applied, flag true: 97437 bytes
ok: the applied template is what the script cuts, and flag off gives the old page

$ cargo xtask contract record pages_
recorded pages_index_default
... (thirteen scenarios)
$ git status --short
 M src/ai_intervention_agent/templates/web_ui.html
```

### Python tests that read the template

The 94 test files that name `web_ui.html`, `templates/` or `render_template`, plus eight more that build the path in another way, ran on a clean copy of `HEAD` and on the worktree.

| Run | Result |
| --- | --- |
| `HEAD`, 94 files | 2 failed, 2654 passed, 1 skipped. Both failures are in `test_documented_commands_and_endpoints_exist_r872.py`. They list names in `docs/rust-rewrite/` that the Python code does not read. |
| Worktree, 94 files | 7 failed, 2650 passed. The same two, and five new ones. |
| Worktree, the eight other files | 176 passed. |

The five new failures read the text of the template. Each one holds a rule that the switch breaks on purpose, and none touches the page that the Python server sends.

| Test | Why it fails |
| --- | --- |
| `test_importmap_bare_specifiers.py::TestWebUiImportMap::test_importmap_precedes_module_scripts` | The loader is a module script that comes first in the source, before the import map of the old branch. The flag-on page has no import map. |
| `test_runtime_behavior.py::TestJinja2TemplateVariableInjection::test_all_template_variables_provided` | `wasm_version` is not in `_get_template_context()`. The Python server never takes that branch. |
| `test_static_asset_versioned_urls.py::test_template_context_provides_every_static_asset_version_variable` | The same variable. |
| `test_runtime_behavior.py::TestStaticResourceIntegrity::test_web_template_referenced_resources_exist` | `/static/js/wasm/boot.js` is not a file of the Python package. The Rust build makes it. |
| `test_pwa_icon_assets.py::test_production_web_asset_routes_reference_existing_files` | The same path. |

The worker rules forbid editing the baseline, so these tests stay as they are. The report lists them for the lead.

The scanners `scripts/check_i18n_html_coverage.py` and `scripts/check_i18n_orphan_keys.py` print the same text on `HEAD` and on the worktree.

## 2. Rust checks

The worktree held the real build of the page in `assets/wasm/` for these runs (section 3). Section 8 repeats the crate tests without a build.

```text
$ cargo fmt --all --check
(no output, exit 0)
$ cargo clippy --workspace --all-targets
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 9.51s
(no warning)
$ cargo test --workspace --no-fail-fast
122 suites: 1072 passed, 0 failed, 0 ignored. Exit 0.
```

The slice adds 52 tests.

| Where | Tests | What they hold |
| --- | --- | --- |
| `assets/wasm.rs`, unit | 14 | The manifest checks (size, sha256, listed copies, a file of another build), the choice of a copy, the validators, 304 and `HEAD`, the types, a folder that is empty or one whole build. |
| `web/wasm_ui.rs`, unit | 6 | The flag words, no lookup of a build when the flag is off, the text of the start failure. |
| `web/headers.rs`, unit | 4 | The old header written out in full, the one token that changes, the header on 200, 304, 404 and 429, and that nothing else changes with the flag. |
| `assets/template.rs`, unit | 3 | The template variables: unset and false equal off, one loader with the nonce and the version. |
| `tests/s1b_wasm_route.rs` | 17 | The route through the whole request pipeline. Types, caching with and without `?v=`, the copy by `Accept-Encoding`, deflate, validators, `HEAD`, ranges, the page and the CSP with the switch on and off, other names, the decoded path, wrong methods, the token wall and the rate limit. |
| `tests/s1b_wasm_start.rs` | 2 | The real binary. Four spellings that turn the flag on, and five values and an absent variable that leave it off, each with the folder that the binary holds. |
| `tests/s1b_service_worker.rs` | 2 | The three files fall under the cache-first rule of `notification-service-worker.js`. |
| `tests/vectors_s1b_template.rs` | 4 | 22 pages with the switch on and 22 with it off against Jinja2, and the old page of `pages_templates`. |

The recorder `tools/golden/vectors/s1b_template.py` renders the real template with Jinja2 and writes `contract/vectors/s1b_template.json.gz`. Two runs write the same file.

## 3. The page build

`cargo xtask build-ui` ran twice, before and after the experiments of section 4. Both runs wrote the version `3f3926353fc2`, so the build is reproducible on this machine. The first run took 73 seconds and the second 18.

```text
$ cargo xtask size-gate
file                raw        gzip      brotli
boot.js             634         403         323
app.js            42699        7522        6384
app_bg.wasm      323513      127676      103383
total            366846      135601      110090
budget 430 KB = 430000 bytes brotli: ok
```

The binary holds the three files and both copies of each, 612,537 bytes together.

A real run of the server with the switch on gives these headers (the nonce is cut):

```text
$ curl -H 'Accept-Encoding: br, gzip' '/static/js/wasm/app_bg.wasm?v=3f3926353fc2'
HTTP/1.1 200 OK
content-disposition: inline; filename=app_bg.wasm.br
content-type: application/wasm
content-length: 103383
cache-control: public, max-age=31536000, immutable
etag: "1796235104.0-103383-2803567356"
content-encoding: br
vary: Accept-Encoding
vary: Origin
content-security-policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval' 'nonce-NONCE'; ...
x-content-type-options: nosniff

$ curl '/static/js/wasm/app.js' -H 'Accept-Encoding: gzip'
content-type: application/javascript; charset=utf-8
content-length: 7522
cache-control: public, max-age=86400
content-encoding: gzip

$ curl '/static/js/wasm/manifest.json'
HTTP/1.1 404 Not Found
content-type: text/html; charset=utf-8
cache-control: no-store
```

## 4. Rebuild of the binary

The folder is ignored by git, and the binary embeds it. The brief asks that a rebuild picks up a new build of the page. A throwaway script outside the repository wrote fake builds into the folder, ran `cargo build -p ai-intervention-agent`, started the binary with `AIIA_WASM_UI=1` and read the files. Files that it took away went to the Trash.

```text
$ python3 pickup.py
files added: served the build 'first' (cargo build took 4 s)
files changed: served the build 'second' (cargo build took 4 s)
files removed: the start stops again, as it should (cargo build took 4 s)
web ui failed: AIIA_WASM_UI asks for the WebAssembly page, but the folder assets/wasm has no manifest.json: run cargo xtask build-ui and build the server again
```

The control takes the line `cargo:rerun-if-changed=assets/wasm` out of `build.rs`. Without it, `rust-embed` does not notice a file that is added.

```text
$ python3 pickup.py control
without the line: files added, cargo build took 0 s, the server stopped: True
web ui failed: AIIA_WASM_UI asks for the WebAssembly page, but the folder assets/wasm has no manifest.json: run cargo xtask build-ui and build the server again
with the line back: served the build 'first' (cargo build took 4 s)
```

## 5. Contract scenarios

Both scenarios ran with the switch off on the Python oracle (recorded) and on the Rust server (verified). The switch on has no golden file, because Python has no such route.

```text
$ cargo xtask contract record s1b_
recorded s1b_wasm_routes_off
recorded s1b_wasm_wall
$ git status --short
?? contract/golden/s1b_wasm_routes_off.json
?? contract/golden/s1b_wasm_wall.json
?? contract/scenarios/s1b_wasm_routes_off.json
?? contract/scenarios/s1b_wasm_wall.json
$ cargo xtask contract verify s1b_
pass    s1b_wasm_routes_off
pass    s1b_wasm_wall
2 scenarios: 2 pass, 0 pending, 0 fail
$ cargo xtask contract verify
88 scenarios: 86 pass, 2 pending, 0 fail
```

No existing golden file changed. The two pending scenarios are the ones in `contract/pending.txt`.

What the Python oracle answers, as recorded:

| Scenario | Steps | Answers |
| --- | --- | --- |
| `s1b_wasm_routes_off` | 30 | 404 for the three names, with and without `?v=`, with every `Accept-Encoding`, `Accept`, `If-None-Match` and `Range`, for `GET` and `HEAD`. 404 for `manifest.json`, the copy names, `BOOT.JS`, the folder, a subfolder, an escaped letter, a doubled slash and a path that goes up twice. 200 for `..%2Fapp.js`, which Flask routes to `js/app.js`. 405 for `POST` and `DELETE`, 200 for `OPTIONS`. 200 for `/` with the old CSP. |
| `s1b_wasm_wall` | 19 | A client from outside (`X-Forwarded-For: 10.1.2.3`) with a token set on the server. 404, not 401, for the three names, the folder, `manifest.json` and a missing script, and 200 for `/static/js/app.js`. The contrast rows get 401: `/static/wasm/boot.js`, `/static/js`, `/api/capabilities`, `/` and a missing page. A right token and a wrong token change nothing on the public paths. |

Four breaks of the Rust server, each run through `cargo xtask contract verify s1b_` (a throwaway script outside the repository put the file back each time):

| Break | Scenarios that fail |
| --- | --- |
| The token wall asks for a token below `/static/js/wasm/` | `s1b_wasm_wall`: the three names are 401 where Python gives 404. |
| The CSP always carries `'wasm-unsafe-eval'` | Both, on the header of every answer. |
| An unknown name gets a bare 404 instead of the page of the static routes | Both, on the body kind and the missing content type. |
| The page always carries the loader | Both, on the body of `/`. |

## 6. Mutation checks

A throwaway script outside the repository broke one rule of the Rust code at a time, ran `--lib` and the four test files of the slice, and put the file back. A break counts as caught when a test fails and the code still compiles. The tree was clean after the run.

| Break | Rule | Tests that fail |
| --- | --- | --- |
| `app_bg.wasm` is sent as `application/octet-stream` | wrong MIME type (required) | `the_types_are_those_of_the_static_scripts_and_exactly_wasm`, `a_range_is_answered_from_the_file_that_was_chosen`, `each_file_has_its_type_and_the_headers_of_a_static_script` |
| `boot.js` is sent as `text/plain` | wrong MIME type | 3 tests, in the route file and in the unit test of the types |
| The token wall asks for a token below `/static/js/wasm/` | missing token exemption (required) | `the_files_are_public_and_the_token_wall_stays_up_for_the_rest` |
| The CSP of the page with the switch on has no `'wasm-unsafe-eval'` | CSP token missing (required) | `every_answer_of_a_server_with_the_switch_on_carries_the_token`, `the_page_has_the_loader_and_the_csp_allows_the_module`, `with_the_page_on_the_module_token_is_the_only_change` |
| The CSP always has the token | the header with the switch off is the old one | 6 tests |
| The pipeline never asks for the token | the switch on reaches the header | 2 tests |
| `gzip` is chosen before `br` | the copy order | 4 tests |
| The route forgets `Vary: Accept-Encoding` | `Vary` | 2 tests |
| A copy is sent without `Content-Encoding` | the copy is labeled | 3 tests |
| The sha256 of a file is not checked | a file of another build is refused | `a_file_of_another_build_is_refused` |
| `y` turns the switch on | the four words | `every_other_value_and_no_value_leave_it_off` |
| Blanks around the word count | the word is stripped | 2 tests |
| The page never gets the loader | the page follows the build | `the_page_has_the_loader_and_the_csp_allows_the_module` |
| `wasm_ui` is always false in the template context | the template variable | 4 tests |
| An unknown name gets a bare 404 | the 404 is that of an unknown static file | 2 tests |
| A switch that is on starts without a build | the start stops | 3 tests |

16 of 16 breaks were caught.

The browser script catches four more breaks. Each ran the whole script against the broken binary.

| Break | What the script reports |
| --- | --- |
| `app_bg.wasm` is `application/octet-stream` | 13 of 129 checks fail: the type of the module over plain HTTP, and on each of the six pages the console check and the check of the type of the module. |
| The CSP of the page has no `'wasm-unsafe-eval'` | Chromium refuses to compile the module and the page does not start: `WebAssembly.instantiateStreaming(): Compiling or instantiating WebAssembly module violates the following Content Security policy directive`. |
| A copy has no `Content-Encoding` | The page does not start: `SyntaxError: Invalid or unexpected token`, because the browser reads brotli bytes as a script. |
| The page has no loader | The page is the old page. It never prints `[aiia] started`, and its scripts get a 404 for the task list. |

## 7. Browsers

`tools/browser/s1b_server.mjs` starts one Rust binary for each of `en`, `zh-CN` and `zh-TW` with `AIIA_WASM_UI=1` and the language in its config file. It also starts an oracle with the proxy of `tools/ui-dev/` as the reference page. It opens each page in each engine.

```text
$ PLAYWRIGHT_DIR=/private/tmp/aiia-pw node tools/browser/s1b_server.mjs
node v24.22.1, playwright 1.64.0, chromium 156.0.8078.4, webkit 27.2
binary /private/tmp/aiia-target-s1b-server/debug/ai-intervention-agent, build 3f3926353fc2
129 of 129 checks pass. (42 seconds)
```

| Group | Checks | What they hold |
| --- | --- | --- |
| `S1b-files` | 35, Chromium only | The three files over plain HTTP: type, cache header with and without `?v=`, `Vary`, `br` before `gzip`, `*`, an own `ETag` for each copy, 304, `HEAD`. Then the 404 of another name and of a copy by its own name. |
| `S1b-page` | 45 per engine | Per language: the page prints `[aiia] started: foundation`, no console message, no page error and no failed request, exactly the three files asked for, one `?v=` that equals the version of the build, 200 with the right type and cache header for each file, `br` or `gzip`, the nonce on the loader, none of the old scripts asked for, the same text, `lang`, `dir` and title as the page behind the proxy, and the language that was chosen. |
| `S1b-worker` | 2 per engine | The service worker is active and controls the page, and its cache holds the three files with their `?v=`. |

Chromium gets the `br` copy of each file. WebKit of Playwright does not list `br` in `Accept-Encoding`, so it gets the `gzip` copy, and the script accepts either.

## 8. A checkout without a build

A fresh checkout has an empty `assets/wasm/`. The real build went to a folder in `/private/tmp`, and `cargo test -p ai-intervention-agent --no-fail-fast` ran.

```text
91 suites: 718 passed, 1 failed.
s1b_wasm_start: 2 passed (the real binary exits with 1 and prints run cargo xtask build-ui)
s1b_wasm_route: 17 passed
s1b_service_worker: 2 passed
vectors_s1b_template: 4 passed
lib: 313 passed
```

The one failure is the flood scenario `pages_index_rate_limit` of the contract suite. It sends 11 requests and expects a 429 for the last one, and the limit is ten a second. The machine had a load average above 30, and the requests spread over two seconds, so the last one got a 200. The scenario passes alone and the whole contract suite passes on the next run, both without a build:

```text
$ cargo xtask contract verify pages_index_rate_limit
pass    pages_index_rate_limit
$ cargo test -p ai-intervention-agent --test contract
test rust_server_matches_the_golden_contract ... ok
```

The build went back into the folder, the binary was built again, and `s1b_wasm_start` passed with the build inside.
