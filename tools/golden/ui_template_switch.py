"""Cut the WASM switch into templates/web_ui.html, and check that the cut is safe.

Usage:
    ui_template_switch.py check          render the old and the cut template, compare
    ui_template_switch.py apply FILE     write the switch into FILE, in place
    ui_template_switch.py diff           print the change as a unified diff

The switch wraps the project scripts of the old page in `{% if not wasm_ui %}` and puts the
loader of the Rust page in the `{% else %}` side. `check` renders the page through the Flask
app of the Python Web UI four times: the old template, the cut template with `wasm_ui` unset,
the cut template with `wasm_ui` false, and the cut template with `wasm_ui` true. It fails
unless the first three are equal byte for byte (the per-request nonce is the only thing it
masks) and the fourth has the loader and none of the project scripts.

Run it with the Python that can import the baseline, with `PYTHONPATH=<worktree>/src`.
The tool serves the migration only. It goes away together with the Python code.
"""

from __future__ import annotations

import difflib
import itertools
import os
import re
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
TEMPLATE = REPO / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
VERSION = "0123456789ab"

LOADER = (
    '    <script type="module" src="/static/js/wasm/boot.js?v={{ wasm_version }}"'
    ' nonce="{{ csp_nonce }}"></script>\n'
)

# Each span runs from the start of `first` to the end of `last`. The third item says whether
# the loader replaces the span (the `else` side) or the span only disappears.
SPANS = [
    (
        '    <link\n      rel="preload"\n'
        '      href="/static/js/app.js?v={{ app_version }}"\n',
        '      href="/static/js/state.js?v={{ state_js_version }}"\n'
        '      as="script"\n    />\n',
        False,
    ),
    (
        "    <script\n      defer\n"
        '      src="/static/js/validation-utils.js?v={{ validation_utils_version }}"\n',
        '      src="/static/js/i18n.js?v={{ i18n_js_version }}"\n'
        '      nonce="{{ csp_nonce }}"\n    ></script>\n',
        False,
    ),
    (
        "    <script\n      defer\n"
        '      src="/static/js/notification-manager.js'
        '?v={{ notification_manager_version }}"\n',
        '      src="/static/js/tri-state-panel-bootstrap.js'
        '?v={{ tri_state_panel_bootstrap_version }}"\n'
        '      nonce="{{ csp_nonce }}"\n    ></script>\n',
        True,
    ),
]

# After the switch, the page with the flag on must hold none of these.
GONE = [
    "/static/js/app.js",
    "/static/js/i18n.js",
    "/static/js/state.js",
    "/static/js/multi_task.js",
    "/static/js/settings-manager.js",
    "/static/js/slash-commands.js",
    "/static/js/tri-state-panel-loader.js",
    "/static/js/tri-state-panel-bootstrap.js",
    "@aiia/tri-state-panel",
]
# These stay: libraries and the inline scripts that carry the page globals.
KEPT = [
    "/static/js/marked.js",
    "/static/js/prism.min.js",
    "/static/js/mathjax-loader.js",
    "window.AIIA_CONFIG_LANG",
    "window.AIIA_LOCALE_VERSIONS",
]


def find_once(text: str, needle: str) -> int:
    count = text.count(needle)
    if count != 1:
        raise SystemExit(f"anchor found {count} times, wanted once:\n{needle}")
    return text.index(needle)


def cut(text: str) -> str:
    """Return the template with the switch cut in."""
    if "wasm_ui" in text:
        raise SystemExit("the template already holds the switch")
    spans = []
    for first, last, with_loader in SPANS:
        start = find_once(text, first)
        end = find_once(text, last) + len(last)
        if end <= start:
            raise SystemExit(f"a span ends before it starts:\n{first}")
        spans.append((start, end, with_loader))
    spans.sort()
    for (_, end, _), (start, _, _) in itertools.pairwise(spans):
        if end > start:
            raise SystemExit("two spans overlap")
    for start, end, with_loader in reversed(spans):
        old = text[start:end]
        if with_loader:
            new = "{% if wasm_ui %}" + LOADER + "{% else %}" + old + "{% endif %}"
        else:
            new = "{% if not wasm_ui %}" + old + "{% endif %}"
        text = text[:start] + new + text[end:]
    return text


def unified_diff(old: str, new: str) -> str:
    name = "src/ai_intervention_agent/templates/web_ui.html"
    return "".join(
        difflib.unified_diff(
            old.splitlines(keepends=True),
            new.splitlines(keepends=True),
            fromfile=f"a/{name}",
            tofile=f"b/{name}",
            n=1,
        )
    )


def render_pages(old: str, new: str) -> dict[str, str]:
    """Render GET / through the real app, once per case, with the nonce masked."""
    from jinja2 import BaseLoader, ChoiceLoader, DictLoader

    from ai_intervention_agent import task_queue_singleton
    from ai_intervention_agent.web_ui import WebFeedbackUI

    state = Path(tempfile.mkdtemp(prefix="aiia-template-"))
    (state / "data").mkdir()
    os.environ["AI_INTERVENTION_AGENT_CONFIG_FILE"] = str(state / "config.toml")
    tasks_file = state / "data" / "tasks.json"
    task_queue_singleton._default_persist_path = lambda: tasks_file  # ty: ignore[invalid-assignment]

    app = WebFeedbackUI(prompt="", port=0).app
    original = app.jinja_env.loader
    if not isinstance(original, BaseLoader):
        raise SystemExit("the app has no template loader")
    env_globals = app.jinja_env.globals

    def render(template: str | None, flag: bool | None) -> str:
        loaders: list[BaseLoader] = [original]
        if template is not None:
            loaders.insert(0, DictLoader({"web_ui.html": template}))
        app.jinja_env.loader = ChoiceLoader(loaders)
        if app.jinja_env.cache is not None:
            app.jinja_env.cache.clear()
        env_globals.pop("wasm_ui", None)
        env_globals.pop("wasm_version", None)
        if flag is not None:
            env_globals["wasm_ui"] = flag  # ty: ignore[invalid-assignment]
            env_globals["wasm_version"] = VERSION  # ty: ignore[invalid-assignment]
        response = app.test_client().get("/")
        if response.status_code != 200:
            raise SystemExit(f"GET / answered {response.status_code}")
        page = response.get_data(as_text=True)
        csp = response.headers.get("Content-Security-Policy", "")
        found = re.search(r"'nonce-([^']+)'", csp)
        if not found:
            raise SystemExit("the answer has no nonce in its CSP")
        return page.replace(found.group(1), "NONCE")

    return {
        "old": render(None, None),
        "old again": render(None, None),
        "cut, flag unset": render(new, None),
        "cut, flag false": render(new, False),
        "cut, flag true": render(new, True),
    }


def check() -> int:
    old = TEMPLATE.read_text(encoding="utf-8")
    new = cut(old)
    pages = render_pages(old, new)
    failures: list[str] = []

    if pages["old"] != pages["old again"]:
        failures.append("the old page differs between two requests: mask more")
    for name in ("cut, flag unset", "cut, flag false"):
        if pages[name] != pages["old"]:
            failures.append(f"{name}: the page is not the old page, byte for byte")

    on = pages["cut, flag true"]
    loader = f'src="/static/js/wasm/boot.js?v={VERSION}"'
    if on.count(loader) != 1:
        failures.append(f"flag true: the loader appears {on.count(loader)} times")
    tag = '<script type="module" src="/static/js/wasm/boot.js'
    if on.count(tag) != 1 or 'nonce="NONCE"></script>' not in on:
        failures.append(
            "flag true: the loader tag is not one module script with a nonce"
        )
    failures.extend(f"flag true: {gone} is still there" for gone in GONE if gone in on)
    failures.extend(f"flag true: {kept} is gone" for kept in KEPT if kept not in on)
    if "{%" in on or "{{" in on:
        failures.append("flag true: a Jinja tag came through")

    for name, page in pages.items():
        print(f"{name:>16}: {len(page.encode('utf-8')):>8} bytes")
    if failures:
        print("\n".join(failures), file=sys.stderr)
        return 1
    print("ok: with the flag off the page is the old page, byte for byte")
    return 0


def main(argv: list[str]) -> int:
    sys.path.insert(0, os.environ.get("AIIA_ORACLE_SRC") or str(REPO / "src"))
    command = argv[1] if len(argv) > 1 else "check"
    if command == "check":
        return check()
    if command == "diff":
        old = TEMPLATE.read_text(encoding="utf-8")
        sys.stdout.write(unified_diff(old, cut(old)))
        return 0
    if command == "apply" and len(argv) == 3:
        target = Path(argv[2])
        target.write_text(cut(target.read_text(encoding="utf-8")), encoding="utf-8")
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
