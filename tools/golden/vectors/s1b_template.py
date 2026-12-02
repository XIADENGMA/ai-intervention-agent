"""Record the main page that Jinja2 renders with the switch of `web_ui.html`.

The template holds `{% if wasm_ui %}` around the project scripts and a loader tag for the Rust
page. The Python server never sets `wasm_ui`, so for it the switch is off. The Rust server
always sets two variables. This recorder renders the template with the real Flask app three
ways:

- `unset`: no variable, as the Python server renders it.
- `false`: `wasm_ui` false and an empty `wasm_version`, which is what the Rust server passes
  with the flag off.
- `true`: `wasm_ui` true and a version, which is what it passes with the flag on.

Pages with the flag on are stored as differences to a base page, as `pages_templates.py` does.
Pages with the flag off are stored as a hash and a length: they must equal the old page, and
`pages_templates` holds that page in full. The recorder fails when `unset` and `false` differ.

The file versions are pinned like in `pages_templates.py`, so the vectors do not depend on the
modification times of a checkout.
"""

from __future__ import annotations

import difflib
import hashlib
import sys
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from flask import g, render_template  # noqa: E402

from ai_intervention_agent import web_ui  # noqa: E402

REPO = Path(__file__).resolve().parents[3]
PACKAGE = REPO / "src" / "ai_intervention_agent"

PIN = "V:{dir}/{path}"
VERSION = "0123456789ab"


def pinned_version(file_path: str) -> str:
    """The pinned replacement of `_compute_file_version`: the path inside the package."""
    return "V:" + Path(file_path).resolve().relative_to(PACKAGE).as_posix()


web_ui._compute_file_version = pinned_version  # ty: ignore[invalid-assignment]

ui = web_ui.WebFeedbackUI(prompt="s1b vectors", task_id="s1b", port=19791)
ui.app.config["TESTING"] = True
ui.limiter.enabled = False


def settings(language: str, dismissed: bool) -> None:
    """Make the page read this language and banner state, as the config file would give them."""
    section = {"language": language, "ios_a2hs_hint_dismissed": dismissed}
    web_ui.get_config = lambda: SimpleNamespace(  # ty: ignore[invalid-assignment]
        get_section=lambda name: dict(section) if name == "web_ui" else {}
    )


def render_index(language: str, dismissed: bool, nonce: str, flag: str) -> str:
    settings(language, dismissed)
    with ui.app.test_request_context("/"):
        g.csp_nonce = nonce
        context = ui._get_template_context()
        if flag == "false":
            context["wasm_ui"] = False
            context["wasm_version"] = ""
        elif flag == "true":
            context["wasm_ui"] = True
            context["wasm_version"] = VERSION
        return render_template("web_ui.html", **context)


def lines(text: str) -> list[str]:
    return text.splitlines(keepends=True)


def difference(base: list[str], text: str) -> list[tuple[int, int, list[str]]]:
    """`(first, last, replacement lines)` for every stretch where `text` differs from `base`."""
    other = lines(text)
    ops: list[tuple[int, int, list[str]]] = []
    matcher = difflib.SequenceMatcher(None, base, other, autojunk=False)
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag != "equal":
            ops.append((i1, i2, other[j1:j2]))
    rebuilt: list[str] = []
    cursor = 0
    for first, last, replacement in ops:
        rebuilt += base[cursor:first] + replacement
        cursor = last
    rebuilt += base[cursor:]
    assert "".join(rebuilt) == text
    return ops


NONCES = [
    "NONCE",
    "Xk3_9aB-QwErTyUiOpAsDg",
    "",
    "a<b>&'\"c",
    "\u5654\U0001f600e\u0301",
]
LANGUAGES = ["auto", "en", "zh-CN", "zh-TW", "ar", "", "<script>&'\""]

combos: list[tuple[str, bool, str]] = []
for language in LANGUAGES:
    for dismissed in (False, True):
        combos.append((language, dismissed, "NONCE"))
for nonce in NONCES[1:]:
    for language in ("auto", "zh-TW"):
        combos.append((language, False, nonce))

base_on = render_index("auto", False, "NONCE", "true")
base_on_lines = lines(base_on)
base_off = render_index("auto", False, "NONCE", "unset")
assert len(base_on) < len(base_off), "the page with the flag on is the shorter one"
assert base_on.count('src="/static/js/wasm/boot.js?v=' + VERSION + '"') == 1

on_cases = []
off_cases = []
for language, dismissed, nonce in combos:
    on = render_index(language, dismissed, nonce, "true")
    on_cases.append(
        {
            "language": language,
            "dismissed": dismissed,
            "nonce": nonce,
            "ops": difference(base_on_lines, on),
        }
    )
    unset = render_index(language, dismissed, nonce, "unset")
    false = render_index(language, dismissed, nonce, "false")
    assert unset == false, f"flag unset and false differ for {language!r}"
    off_cases.append(
        {
            "language": language,
            "dismissed": dismissed,
            "nonce": nonce,
            "sha256": hashlib.sha256(unset.encode("utf-8")).hexdigest(),
            "bytes": len(unset.encode("utf-8")),
        }
    )

data = {
    "pin": PIN,
    "version": VERSION,
    "on_base": base_on_lines,
    "on": on_cases,
    "off": off_cases,
}

path = write_vectors("s1b_template", data)
print(
    f"wrote {path} with {len(on_cases)} pages with the flag on and {len(off_cases)} with it off"
)
