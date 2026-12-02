"""Record the HTML that the Python server renders for `/` and `/offline.html`.

The Rust port renders `web_ui.html` and `offline.html` with its own engine in
`crates/ai-intervention-agent/src/assets/template.rs`. Its output has to match Jinja2 byte for byte.
This recorder renders both templates with the real Flask app for a set of settings and nonces.

The file versions are pinned: the recorder replaces `_compute_file_version` with a function that
names the file, so the vectors do not depend on the modification times of a checkout. The Rust test
pins the same names. Each page is stored as the difference to a base page, because the pages differ
in a handful of lines and one page has 100 KB.
"""

from __future__ import annotations

import difflib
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


def pinned_version(file_path: str) -> str:
    """The pinned replacement of `_compute_file_version`: the path inside the package."""
    return "V:" + Path(file_path).resolve().relative_to(PACKAGE).as_posix()


web_ui._compute_file_version = pinned_version  # ty: ignore[invalid-assignment]

ui = web_ui.WebFeedbackUI(prompt="pages vectors", task_id="pages", port=19790)
ui.app.config["TESTING"] = True
ui.limiter.enabled = False


def settings(language: str, dismissed: bool) -> None:
    """Make the page read this language and banner state, as the config file would give them."""
    section = {"language": language, "ios_a2hs_hint_dismissed": dismissed}
    web_ui.get_config = lambda: SimpleNamespace(  # ty: ignore[invalid-assignment]
        get_section=lambda name: dict(section) if name == "web_ui" else {}
    )


def render_index(language: str, dismissed: bool, nonce: str) -> str:
    settings(language, dismissed)
    with ui.app.test_request_context("/"):
        g.csp_nonce = nonce
        return render_template("web_ui.html", **ui._get_template_context())


def render_offline(nonce: str) -> str:
    with ui.app.test_request_context("/offline.html"):
        g.csp_nonce = nonce
        return render_template("offline.html")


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
    "line\nbreak",
]
LANGUAGES = [
    "auto",
    "en",
    "zh-CN",
    "zh-TW",
    "zh-cn",
    "ZH-TW",
    "ar",
    "",
    " en",
    "<script>&'\"",
    "\u65e5\u672c\u8a9e",
    "\u2028\u2029\x7f\x01",
    "\U0001f600",
    "pseudo",
]

base_index = render_index("auto", False, "NONCE")
base_index_lines = lines(base_index)

index_cases = []
seen = set()


def add_index(language: str, dismissed: bool, nonce: str) -> None:
    key = (language, dismissed, nonce)
    if key in seen:
        return
    seen.add(key)
    text = render_index(language, dismissed, nonce)
    index_cases.append(
        {
            "language": language,
            "dismissed": dismissed,
            "nonce": nonce,
            "ops": difference(base_index_lines, text),
        }
    )


for language in LANGUAGES:
    for dismissed in (False, True):
        add_index(language, dismissed, "NONCE")
for nonce in NONCES:
    for language in ("auto", "en", "zh-TW"):
        add_index(language, nonce == "", nonce)

base_offline = render_offline("NONCE")
base_offline_lines = lines(base_offline)
offline_cases = [
    {"nonce": nonce, "ops": difference(base_offline_lines, render_offline(nonce))}
    for nonce in NONCES
]


# The route and the direct render give one page, so the Rust test can compare a route's body
# with `render_index`. The route's nonce comes from its own CSP header.
def nonce_of(response) -> str:
    csp = response.headers["Content-Security-Policy"]
    return csp.split("'nonce-")[1].split("'")[0]


settings("en", True)
client = ui.app.test_client()
response = client.get("/")
assert response.status_code == 200
assert response.get_data(as_text=True) == render_index("en", True, nonce_of(response))
response = client.get("/offline.html")
assert response.status_code == 200
assert response.get_data(as_text=True) == render_offline(nonce_of(response))

data = {
    "pin": PIN,
    "version": web_ui.get_project_version(),
    "index_base": base_index_lines,
    "index": index_cases,
    "offline_base": base_offline_lines,
    "offline": offline_cases,
}

path = write_vectors("pages_templates", data)
print(
    f"wrote {path} with {len(index_cases)} index pages and {len(offline_cases)} offline pages"
)
