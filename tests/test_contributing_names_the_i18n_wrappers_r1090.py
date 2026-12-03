"""CONTRIBUTING names the i18n wrappers, and the regex of the orphan-key scanner knows them.

``.github/CONTRIBUTING.md`` (and zh-CN) says which helpers of the extension (``packages/vscode/``)
call ``AIIA_I18N.t``, and which Rust type implements the translate seam of the page. The names
must match the code: ``_t``/``t`` are not all in ``i18n.js``, and ``tl`` lives in ``webview.ts``.

This module locks:

* each helper the page names is recognised by the call-site regex of
  ``scripts/check_i18n_orphan_keys.py`` and defined in a script of the extension (comments
  excluded);
* EN and zh-CN name the same helpers;
* every regex-recognised wrapper that a script of the repo defines is named on the page;
* the Rust type and the file the page names for the translate seam exist.

Small samples keep false positives from passing silently.

Before the cutover the page held a table of wrappers with their defining files, a printed copy of
the scanner regex and many ``file`` -> ``name`` pointers. The rewrite of the guide replaced them
with two sentences, so the pins that read the table, the regex block and the pointers went with
them, and these pins read the sentences.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

import pytest

from tests.test_documented_commands_and_endpoints_exist_r872 import (
    read,
    rel,
)

REPO = Path(__file__).resolve().parents[1]
if str(REPO) not in sys.path:
    sys.path.insert(0, str(REPO))

from scripts.check_i18n_orphan_keys import (
    JS_T_CALL_RE,
    _strip_source_comments,
)

PAGES = {
    "en": REPO / ".github" / "CONTRIBUTING.md",
    "zh-CN": REPO / ".github" / "CONTRIBUTING.zh-CN.md",
}
PACKAGE_ROOT = REPO / "src" / "ai_intervention_agent"
SCRIPT_DIRS = (PACKAGE_ROOT / "static" / "js", REPO / "packages" / "vscode")
SCRIPT_SUFFIXES = (".js", ".ts", ".mjs")
IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")


# --------------------------------------------------------------------------- reading the page


def paragraph_with(text: str, *needles: str) -> str:
    """The first paragraph (a run of lines without a blank line) that holds every needle."""
    for chunk in re.split(r"\n\s*\n", text):
        if all(needle in chunk for needle in needles):
            return chunk
    raise AssertionError(f"no paragraph holds {needles!r}")


def helper_names(text: str) -> list[str]:
    """The wrappers the page names for the extension: the backticked plain names (no path, no
    ``AIIA_I18N.t``) of the paragraph that says they call ``AIIA_I18N.t``."""
    paragraph = paragraph_with(text, "AIIA_I18N.t", "packages/vscode/")
    spans = re.findall(r"`([^`]+)`", paragraph)
    return [span for span in spans if IDENTIFIER.fullmatch(span)]


def rust_pointer(text: str) -> tuple[list[str], list[str]]:
    """``(names, files)`` of the paragraph that tells where the translate seam of the page is."""
    paragraph = paragraph_with(text, "crates/aiia-ui/src/i18n.rs", "seams.rs")
    spans = re.findall(r"`([^`]+)`", paragraph)
    return (
        [span for span in spans if IDENTIFIER.fullmatch(span)],
        [span for span in spans if span.endswith(".rs")],
    )


def defines(source: str, name: str) -> bool:
    """Whether the JS / TS ``source`` defines the function ``name`` (``NS.member``: the namespace and the member)."""
    code = _strip_source_comments(source)
    if "." in name:
        namespace, member = name.split(".", 1)
        return bool(re.search(rf"\b{re.escape(namespace)}\s*=", code)) and defines(
            source, member
        )
    declared = re.escape(name)
    return bool(
        re.search(
            rf"\bfunction\s+{declared}\s*\(|\b(?:const|let|var)\s+{declared}\s*=",
            code,
        )
    )


def python_defines(source: str, name: str) -> bool:
    declared = re.escape(name)
    return bool(
        re.search(
            rf"(?m)^\s*(?:def|class)\s+{declared}\b|^\s*{declared}\s*(?::[^=\n]+)?=",
            source,
        )
    )


def registered_names() -> set[str]:
    """The wrapper names the call-site regex of the scanner lists (``_?tl?`` is four of them)."""
    group = re.search(r"\(\?<!\[\.\\w\]\)\(\?:([^)]*)\)", JS_T_CALL_RE.pattern)
    assert group is not None, (
        "the scanner's regex no longer has the wrapper alternation"
    )
    names: set[str] = {"AIIA_I18N.t"}
    for alternative in group.group(1).split("|"):
        if alternative == "_?tl?":
            names |= {"t", "tl", "_t", "_tl"}
        else:
            names.add(alternative)
    return names


def script_files() -> list[Path]:
    return sorted(
        path
        for root in SCRIPT_DIRS
        for path in root.rglob("*")
        if path.suffix in SCRIPT_SUFFIXES
        and not path.name.endswith(".min.js")
        and "node_modules" not in path.parts
        and "vendor" not in path.parts
        and "dist" not in path.parts  # build output, git-ignored
        and ".vscode-test" not in path.parts
    )


# --------------------------------------------------------------------------- the scanners, on samples


def test_helper_names_reads_the_names_and_not_the_paths() -> None:
    text = (
        "intro\n\nIn the extension, the helpers `t`, `_t` and `hostT` in\n"
        "`packages/vscode/` call `AIIA_I18N.t` of `packages/vscode/i18n.js`.\n\n"
        "`other` is not in that paragraph.\n"
    )
    assert helper_names(text) == ["t", "_t", "hostT"]


def test_helper_names_refuses_a_page_without_the_sentence() -> None:
    with pytest.raises(AssertionError, match="no paragraph holds"):
        helper_names("`t` calls `AIIA_I18N.t`, but names no extension directory")


def test_rust_pointer_reads_the_type_and_the_files() -> None:
    text = (
        "`I18n` in `crates/aiia-ui/src/i18n.rs` implements the translate seam of\n"
        "`crates/aiia-ui/src/seams.rs`.\n"
    )
    assert rust_pointer(text) == (
        ["I18n"],
        ["crates/aiia-ui/src/i18n.rs", "crates/aiia-ui/src/seams.rs"],
    )


@pytest.mark.parametrize(
    ("source", "name", "expected"),
    [
        ("function _tl(key, fallback) {}", "_tl", True),
        ("function _tl(key, fallback) {}", "t", False),
        ("function tl(key) {}", "t", False),
        ("const hostT = (key) => key", "hostT", True),
        ("  var t = typeof value", "t", True),
        ("// function t(key) {}\n", "t", False),
        ("/* function t(key) {} */\nfunction other() {}", "t", False),
        ("function tOrFallbackX(key) {}", "tOrFallback", False),
        ("function t(key) {}\nwindow.AIIA_I18N = api", "AIIA_I18N.t", True),
        ("function t(key) {}", "AIIA_I18N.t", False),
        ("window.AIIA_I18N = api", "AIIA_I18N.t", False),
    ],
)
def test_defines_reads_a_definition_and_nothing_else(
    source: str, name: str, expected: bool
) -> None:
    assert defines(source, name) is expected


@pytest.mark.parametrize(
    ("source", "name", "expected"),
    [
        ("JS_T_CALL_RE = re.compile(\n", "JS_T_CALL_RE", True),
        ("    _CALLSITE_RES: tuple[int, ...] = (\n", "_CALLSITE_RES", True),
        ("def main():\n", "main", True),
        ("print(JS_T_CALL_RE)\n", "JS_T_CALL_RE", False),
        ("# JS_T_CALL_RE = 1\n", "JS_T_CALL_RE", False),
    ],
)
def test_python_defines_reads_a_definition_and_nothing_else(
    source: str, name: str, expected: bool
) -> None:
    assert python_defines(source, name) is expected


def test_registered_names_expands_the_short_form() -> None:
    names = registered_names()
    assert {"t", "tl", "_t", "_tl", "hostT", "tOrFallback", "AIIA_I18N.t"} <= names


# --------------------------------------------------------------------------- the pins


@pytest.mark.parametrize("lang", sorted(PAGES))
def test_the_page_names_helpers_to_check(lang: str) -> None:
    names = helper_names(read(PAGES[lang]))
    assert len(names) >= 4, f"{rel(PAGES[lang])}: only {names} read"
    assert len(set(names)) == len(names), f"{rel(PAGES[lang])}: a helper is named twice"


@pytest.mark.parametrize("lang", sorted(PAGES))
def test_every_helper_the_page_names_is_registered_and_defined_in_the_extension(
    lang: str,
) -> None:
    problems: list[str] = []
    sources = [read(path) for path in script_files()]
    for name in helper_names(read(PAGES[lang])):
        if not JS_T_CALL_RE.search(f"{name}('a.b')"):
            problems.append(
                f"`{name}` is not recognised by the call-site regex of check_i18n_orphan_keys.py"
            )
        if not any(defines(source, name) for source in sources):
            problems.append(f"`{name}` is not defined in a script of the repo")
    assert not problems, f"{rel(PAGES[lang])}:\n  " + "\n  ".join(problems)


def test_both_pages_name_the_same_helpers() -> None:
    assert helper_names(read(PAGES["en"])) == helper_names(read(PAGES["zh-CN"]))


def test_every_registered_wrapper_that_a_script_defines_is_named_on_the_page() -> None:
    listed = {*helper_names(read(PAGES["en"])), "AIIA_I18N.t"}
    sources = {path: read(path) for path in script_files()}
    missing: dict[str, list[str]] = {}
    for name in sorted(registered_names() - listed):
        homes = [rel(path) for path, source in sources.items() if defines(source, name)]
        if homes:
            missing[name] = homes
    assert not missing, (
        "the regex recognises these wrappers and these files define them, but "
        f"CONTRIBUTING does not name them: {missing}"
    )


@pytest.mark.parametrize("lang", sorted(PAGES))
def test_the_rust_type_and_files_the_page_names_exist(lang: str) -> None:
    names, files = rust_pointer(read(PAGES[lang]))
    assert names, f"{rel(PAGES[lang])} names no type for the translate seam"
    sources = []
    for path in files:
        target = REPO / path
        assert target.is_file(), (
            f"{rel(PAGES[lang])}: `{path}` is not a file of the repo"
        )
        sources.append(read(target))
    for name in names:
        assert any(
            re.search(rf"\b(?:struct|enum|trait|type)\s+{re.escape(name)}\b", source)
            for source in sources
        ), f"{rel(PAGES[lang])}: no file it names defines `{name}`"
