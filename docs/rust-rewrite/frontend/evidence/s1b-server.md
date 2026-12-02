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
