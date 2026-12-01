# Contributor guide: Invariant tests

> **What this guide is.** Pattern notes for the repo's `tests/test_*_invariant_*.py`
> and related guard tests. Read this before you add a feature that must not rot
> quietly, before you delete a guard test, or when CI fails on a test that does
> not look like a runtime check.

> **What this guide is not.** A general testing tutorial. For day-to-day pytest
> discipline see [`docs/workflow.md`](workflow.md) and the modules under `tests/`.

> **简体中文版本**: [`contributor-guide-invariant-tests.zh-CN.md`](contributor-guide-invariant-tests.zh-CN.md).

## 1. What is an invariant test?

An **invariant test** asserts a structural property of the codebase or its
artifacts that must stay true across refactors. It is not a behavioral test that
runs the product and checks outputs. It is a contract on shape, wiring, or docs.

Three examples the tree locks today:

- `docs/observability/grafana-dashboard*.json` may only reference `aiia_*` metric
  names that appear in `src/ai_intervention_agent/web_ui_routes/system.py`.
  Renaming a metric in Python otherwise breaks imported Grafana panels with no
  loud failure.
- `src/ai_intervention_agent/static/js/state.js` and
  `packages/vscode/webview-state.js` must stay byte-identical. The VS Code
  webview cannot import outside `packages/vscode`, so the two copies must move
  together.
- `scripts/smoke_test_r50.py` `needed` must list every scalar field in the
  `SSEBusStatsSnapshot` TypedDict in `web_ui_routes/task.py`, so production smoke checks do
  not miss a new SSE field.

Most invariant tests finish in milliseconds and pay back on every refactor and
every onboarding.

## 2. When to write one

Before you add a feature, ask:

1. **Does correctness depend on more than one file staying in sync?** If yes, plan
   a guard test. If one module owns the truth, behavioral tests may suffice.
2. **Would a reviewer reliably catch the rule?** Metric name parity between JSON
   and Python often slips review. A positive integer bound on a config field
   usually does not.
3. **Will the feature outlive you?** Write the guard so the next contributor does
   not unwind the rule by accident.
4. **Is failure silent?** Blank Grafana panels and stale minified assets are
   silent. Startup crashes are loud; normal CI already catches those.
5. **Is failure cost higher than test cost?** A half-hour guard often saves hours
   of debugging and user-visible outages.

## 3. Five recurring patterns

The guards in `tests/` cluster into five patterns. Pick the closest fit and read
an existing test before you add another.

### Pattern A (static string or source anchor)

**Use case:** forbid or require a substring, or anchor a file to a snippet.

**Example:** `tests/test_notification_manager_console_noise_invariant_r216.py`
requires zero `console.log(` calls in `notification-manager.js` (use
`console.debug(` in production).

```python
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TARGET = REPO_ROOT / "src" / "..." / "your_file.js"


def test_no_console_log_calls() -> None:
    source = TARGET.read_text(encoding="utf-8")
    count = source.count("console.log(")
    assert count == 0, (
        f"{TARGET.name} contains {count} console.log(...) call(s); "
        "use console.debug(...) for production-quiet logging."
    )
```

Move to Pattern B when comments or string literals cause false positives, when
you must count real call sites, or when you need paired calls (every X must
have a matching Y).

### Pattern B (AST call-site enumeration)

**Use case:** count or constrain calls and references structurally.

**Example:** `tests/test_sse_event_schemas_r198.py` walks `src/ai_intervention_agent/**/*.py`,
parses with `ast.parse`, collects `_sse_bus.emit("<literal>", ...)` event types,
and requires each literal in `EVENT_SCHEMAS` inside `sse_event_schemas.py`.

```python
import ast
from pathlib import Path


def _emit_event_types(path: Path) -> set[str]:
    tree = ast.parse(path.read_text(encoding="utf-8"))
    found: set[str] = set()
    for node in ast.walk(tree):
        if (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Attribute)
            and node.func.attr == "emit"
            and node.args
            and isinstance(node.args[0], ast.Constant)
            and isinstance(node.args[0].value, str)
        ):
            found.add(node.args[0].value)
    return found
```

AST ignores `"emit"` inside comments and unrelated identifiers. Regex does not.

### Pattern C (JSON or YAML structure)

**Use case:** lock config or shipped data files.

**Example:** `tests/test_grafana_dashboard_invariant_r220.py` loads
`docs/observability/grafana-dashboard.json` and checks schema version, stable
`uid`, panel count, unique titles, and `aiia_*` metric presence in `system.py`.

```python
import json
from pathlib import Path

DASHBOARD = Path(__file__).resolve().parent.parent / "docs" / "..."


def test_dashboard_structure() -> None:
    data = json.loads(DASHBOARD.read_text(encoding="utf-8"))
    panels = data.get("panels") or []
    assert len(panels) == 7, (
        f"Panel count drifted: expected 7, got {len(panels)}. "
        "If you intentionally changed panels, update this expected count."
    )
    titles = [p.get("title") for p in panels]
    assert len(titles) == len(set(titles)), "Duplicate panel titles"
```

When you lock a count, say in the test message how to update the expectation.

### Pattern D (locale parity)

**Use case:** `en.json` and `zh-CN.json` (and other locales) must stay aligned.

**Example:** `tests/test_i18n_locale_key_parity.py` compares key sets, leaf types, and
`{{placeholder}}` names across the Web UI locales and the VS Code mirror.
`tests/test_feat_i18n_untranslated_keys_audit_r350.py` checks a different thing: it flags
zh-CN strings that still match English above a small ratio ceiling.

```python
import json
from pathlib import Path

LOCALES = Path(__file__).resolve().parent.parent / "src" / "..." / "static" / "locales"


def test_bilingual_key_parity() -> None:
    en = json.loads((LOCALES / "en.json").read_text())
    zh = json.loads((LOCALES / "zh-CN.json").read_text())

    def flatten(prefix: str, obj: dict) -> dict[str, str]:
        result: dict[str, str] = {}
        for k, v in obj.items():
            full_key = f"{prefix}.{k}" if prefix else k
            if isinstance(v, dict):
                result.update(flatten(full_key, v))
            elif isinstance(v, str):
                result[full_key] = v
        return result

    en_keys = flatten("", en)
    zh_keys = flatten("", zh)
    missing_in_zh = set(en_keys) - set(zh_keys)
    assert not missing_in_zh, f"zh-CN missing keys: {sorted(missing_in_zh)}"
```

After you add keys, regenerate pseudo-locale output when your change touches
strings: `uv run python scripts/gen_pseudo_locale.py`.

### Pattern E (cross-file byte parity)

**Use case:** two paths must carry the same bytes (Web UI vs VS Code webview).

**Example:** `tests/test_state_machine.py` (
`TestJsSync.test_two_js_files_are_byte_identical`) compares
`state.js` and `webview-state.js`.

```python
import hashlib
from pathlib import Path

TWIN_A = Path(__file__).resolve().parent.parent / "src" / "..."
TWIN_B = Path(__file__).resolve().parent.parent / "packages" / "..."


def test_twins_are_byte_identical() -> None:
    a_hash = hashlib.sha256(TWIN_A.read_bytes()).hexdigest()
    b_hash = hashlib.sha256(TWIN_B.read_bytes()).hexdigest()
    assert a_hash == b_hash, (
        f"{TWIN_A.name} and {TWIN_B.name} diverged. "
        "Copy fixes to both twins; the webview cannot import outside packages/vscode."
    )
```

## 4. Anti-patterns to avoid

- Do not duplicate a behavioral test. If runtime tests already fail when the
  handler breaks, you do not need `test_handler_function_exists`.
- Do not lock a count that must grow without bound (for example tool count). Use
  `>=` or a sane band when the set is meant to expand.
- Do not parse the same tree in thirty tests without caching; use module-level
  constants or `setUpModule`.
- Do not leave a guard without a module docstring that says what drift it
  prevents and how to fix a failure.
- Do not pull production-only data into invariant tests. Keep those in
  `scripts/smoke_test_*.py` or dedicated integration jobs.

## 5. Workflow

1. Decide a guard is warranted (§2).
2. Pick the closest pattern (§3) and copy an existing test file as a template.
3. Add `tests/test_<feature>_…py` beside related tests; match local naming in
   that folder.
4. Open with a module docstring: what drift you block, what files matter, how
   to fix a typical failure.
5. Prefer `unittest.TestCase` to match neighboring modules.
6. Run `uv run pytest path/to/your/test_file.py` on a clean tree.
7. Break the rule on purpose once and confirm the message tells a contributor
   what to edit. Rewrite weak messages before you merge.
8. Land the guard with the feature it protects and note the behavior in
   `CHANGELOG.md` if user-visible.

## 6. Invariant test map

This map samples families of guard tests under `tests/`. The tree holds many more;
search by topic name. Add a row only when you introduce a new family or pattern.

### Source and string checks

| Test file | Locks |
| --- | --- |
| `tests/test_notification_manager_console_noise_invariant_r216.py` | `notification-manager.js` has no `console.log(` calls and keeps at least 20 `console.debug(` calls. |
| `tests/test_static_js_console_log_demotion_invariant_r217.py` | Listed project JS files keep `console.log(` at zero. |

### AST call-site checks

| Test file | Locks |
| --- | --- |
| `tests/test_sse_event_schemas_r198.py` | Every `_sse_bus.emit` literal is listed in `EVENT_SCHEMAS`. |

### JSON and YAML structure

| Test file | Locks |
| --- | --- |
| `tests/test_grafana_dashboard_invariant_r220.py` | Overview Grafana JSON matches `system.py` metric names and layout rules. |

### Locale parity

| Test file | Locks |
| --- | --- |
| `tests/test_feat_i18n_untranslated_keys_audit_r350.py` | Untranslated zh-CN strings stay under the configured ratio ceiling. |
| `tests/test_i18n_locale_key_parity.py` | Every Web UI locale and the VS Code mirror match `en.json` in keys, leaf types, and `{{placeholder}}` names. |

### Cross-file parity

| Test file | Locks |
| --- | --- |
| `tests/test_smoke_test_r50_field_drift_invariant_r215.py` | `smoke_test_r50.py` `needed` matches the scalar fields of `SSEBusStatsSnapshot`. |
| `tests/test_state_machine.py` | Web UI `state.js` and VS Code `webview-state.js` stay byte-identical. |

### Docs facts

| Test file | Locks |
| --- | --- |
| `tests/test_documented_commands_and_endpoints_exist_r872.py` | Documented `npm run` scripts, HTTP routes, environment variables, and `localStorage` keys exist in the repo. |
| `tests/test_links_into_the_repo_resolve_r1091.py` | Absolute `github.com/.../blob/main/...` links in code, templates, and the served API docs point to real files and headings. |
| `tests/test_markdown_anchor_links_resolve_r910.py` | Intra-doc `#fragment` links resolve to heading slugs. |
| `tests/test_references_into_the_code_resolve_r1088.py` | Backtick repo paths in docs exist in the tree, and no page or comment cites a source line number. |
| `tests/test_docs_say_what_the_code_does.py` | Defaults, routes, steps, and commands that the docs state match the code. |
| `tests/test_outward_text_uses_american_spelling.py` | Docs, templates, scripts, and Python sources use one (American) spelling. |
| `tests/test_the_screens_use_one_vocabulary.py` | No locale text uses a retired word, and `docs/product.md` and `docs/product.zh-CN.md` name the settings screens as they read. |

### Build artifacts

| Test file | Locks |
| --- | --- |
| `tests/test_static_precompress_production_invariant_r213.py` | Shipped static files have matching `.gz` and `.br` siblings. |
| `tests/test_build_artifact_freshness_matrix_invariant_r246.py` | Generator freshness hooks stay registered in pre-commit config. |
| `tests/test_i18n_pseudo_locale.py` | Generated pseudo-locale output matches the checker expectations. |

### Security and privacy

| Test file | Locks |
| --- | --- |
| `tests/test_tool_definition_is_for_the_model_r873.py` | MCP tool description text is written for the model, not operators only. |
| `tests/test_log_lines_carry_lengths_not_text_r832.py` | Log lines record payload lengths, not raw user text. |

### Accessibility and contrast

| Test file | Locks |
| --- | --- |
| `tests/test_decorative_svgs_aria_hidden_invariant_r230.py` | Decorative SVGs in `web_ui.html` carry `aria-hidden="true"` and `focusable="false"`. |
| `tests/test_white_text_contrast_everywhere_r983.py` | White text on any opaque background meets WCAG AA (4.5:1) in both themes. |

### Runtime and HTTP contracts

| Test file | Locks |
| --- | --- |
| `tests/test_stale_precompressed_fallback_r710.py` | Stale `.br` or `.gz` siblings are not served when the source is newer. |
| `tests/test_forced_colors_r1103.py` | Core UI remains usable under `forced-colors` media queries. |
| `tests/test_i18n_dynamic_content_guard_r709.py` | `translateDOM` does not overwrite text that JS wrote (task prompt, placeholders, status lines). |

### Meta (this guide)

| Test file | Locks |
| --- | --- |
| `tests/test_invariant_test_guide_catalogue_r227.py` | Catalog paths in this guide exist and match across languages. |
| `tests/test_feat_contributor_guide_bilingual_parity_r400.py` | English and Chinese guides keep section parity. |

## 7. Further reading

- [`docs/architecture.md`](architecture.md): components, queues, and extension boundaries.
- [`docs/workflow.md`](workflow.md): local dev, pytest layout, and review habits.
- [`docs/release-recovery.md`](release-recovery.md) and
  [`docs/release-checklist.md`](release-checklist.md): release steps many guards automate.
- [`docs/configuration.md`](configuration.md): config files and environment variables.
- [`docs/i18n.md`](i18n.md): locale files, ICU messages, and pseudo-locale generation.
- [`docs/mcp_tools.md`](mcp_tools.md): MCP surface exposed to clients.
- [`docs/performance.md`](performance.md): static assets, caching, and measurement notes.
- [`docs/security/dependency-audit.md`](security/dependency-audit.md): third-party audit process.
- [`docs/troubleshooting.md`](troubleshooting.md): common failure modes and fixes.
