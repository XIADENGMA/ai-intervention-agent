"""R1090: the i18n wrapper checklist names the files that define each wrapper, and the regex it prints is the scanner's.

``.github/CONTRIBUTING.md`` (and its Chinese twin) tells a contributor which i18n wrapper functions the project
has, where each one is defined, and which regex has to learn a new wrapper.  Read against the code, the table
was wrong in its first two rows:

* ``_t`` / ``t`` were said to live in ``static/js/i18n.js`` ("universal Web UI t()").  ``i18n.js`` defines the
  namespace ``AIIA_I18N`` and its ``t``; the page's global ``t`` is ``app.js``'s, ``_t`` is ``multi_task.js``'s
  (three more files keep a private copy of it), and the VS Code panel defines its own ``t`` in two scripts;
* ``_tl`` was said to live in ``i18n.js`` and to be "t() + locale interpolation".  It is a helper of
  ``settings-manager.js`` that returns a fallback string when the key is missing and takes no parameters.

A contributor who followed the table to ``i18n.js`` looked for the wrapper in a file that does not have it.  The
older tests only check that a backticked identifier is a word of the code somewhere (R1089) and that a path
exists (R1088); neither asks whether *that file* holds *that name*.

What this module pins (facts, not wording):

* every row of the wrapper table, on both pages, names a wrapper the call-site regex of
  ``scripts/check_i18n_orphan_keys.py`` recognises, and the wrapper is defined in every file the row lists
  (comments do not count);
* the two pages list the same wrappers in the same files;
* every wrapper that the regex recognises and that some script really defines is in the table;
* the regex block printed under "Regex pattern" is the scanner's regex, apart from the placeholder name;
* every ``file`` -> ``name`` pair of a living page names something that file defines (the checklist's five
  "keeps its own copy of the wrapper list" entries are such pairs).

The scanners are tested on small samples, so that a pin that matches nothing cannot pass unseen.

Pattern: A (documentation vs. repository facts).
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

import pytest

from tests.test_documented_commands_and_endpoints_exist_r872 import (
    living_docs,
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
# the table writes ``static/js/...`` for the Web UI package; the other paths start at the repo root
PACKAGE_ROOT = REPO / "src" / "ai_intervention_agent"
SCRIPT_DIRS = (PACKAGE_ROOT / "static" / "js", REPO / "packages" / "vscode")
SCRIPT_SUFFIXES = (".js", ".ts", ".mjs")
PLACEHOLDER = "|YOUR_NEW_NAME"

# the regex block sits under this marker on each page
REGEX_MARKERS = {"en": "**Regex pattern**", "zh-CN": "**正则模式**"}

# a ``file`` -> ``name`` pointer: the file defines the name
POINTER = re.compile(
    r"`(?P<file>[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)+\.(?:py|js|ts|mjs))`\s*(?:→|->)\s*`(?P<name>[A-Za-z_][A-Za-z0-9_]*)`"
)


# --------------------------------------------------------------------------- reading the table


def wrapper_rows(text: str) -> list[tuple[str, list[str]]]:
    """``(wrapper, files)`` for each row of the table that starts with ``| Wrapper |``."""
    lines = text.splitlines()
    start = next(i for i, line in enumerate(lines) if line.startswith("| Wrapper |"))
    rows: list[tuple[str, list[str]]] = []
    for line in lines[start + 2 :]:  # the header and its separator
        if not line.startswith("|"):
            break
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        names = re.findall(r"`([^`]+)`", cells[0])
        assert len(names) == 1, f"one wrapper per row, got {names!r} in {line!r}"
        files = [p for p in re.findall(r"`([^`]+)`", cells[1]) if "/" in p]
        rows.append((names[0], files))
    return rows


def source_file(path: str) -> Path:
    for root in (PACKAGE_ROOT, REPO):
        candidate = root / path
        if candidate.is_file():
            return candidate
    raise AssertionError(f"{path} is not a file of the Web UI package or of the repo")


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


def regex_block(text: str, marker: str) -> str:
    after = text.split(marker, 1)[1]
    return after.split("```", 2)[1].strip("\n")


def pointers(text: str) -> list[tuple[str, str]]:
    return [(m.group("file"), m.group("name")) for m in POINTER.finditer(text)]


# --------------------------------------------------------------------------- the scanners, on samples


def test_wrapper_rows_reads_each_row() -> None:
    table = (
        "intro\n\n| Wrapper | Where defined | Used for |\n|---|---|---|\n"
        "| `t` | `static/js/app.js`, `packages/vscode/webview-ui.js` | a thin wrapper |\n"
        "| `AIIA_I18N.t` | `static/js/i18n.js` (namespace) | the implementation |\n\nafter\n"
    )
    assert wrapper_rows(table) == [
        ("t", ["static/js/app.js", "packages/vscode/webview-ui.js"]),
        ("AIIA_I18N.t", ["static/js/i18n.js"]),
    ]


def test_wrapper_rows_refuses_a_row_with_two_wrappers() -> None:
    table = "| Wrapper | Where | Used |\n|---|---|---|\n| `_t` / `t` | `static/js/a.js` | x |\n"
    with pytest.raises(AssertionError, match="one wrapper per row"):
        wrapper_rows(table)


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


def test_pointers_find_a_file_and_the_name_it_defines() -> None:
    text = (
        "1. `scripts/check_i18n_orphan_keys.py` → `JS_T_CALL_RE`\n"
        "2. `tests/test_x.py` -> `_NAME`\n"
        "`minify_assets.py` → `precompress_static.py`\n"
        "`bump_version.py --check` → `minify_assets.py`\n"
    )
    assert pointers(text) == [
        ("scripts/check_i18n_orphan_keys.py", "JS_T_CALL_RE"),
        ("tests/test_x.py", "_NAME"),
    ]


def test_regex_block_is_the_first_fence_after_the_marker() -> None:
    text = "x\n```\nnot this\n```\n\n**Regex pattern**:\n\n```\n(?:a|b)\n```\n\n```\nnor this\n```\n"
    assert regex_block(text, "**Regex pattern**") == "(?:a|b)"


def test_registered_names_expands_the_short_form() -> None:
    names = registered_names()
    assert {"t", "tl", "_t", "_tl", "hostT", "tOrFallback", "AIIA_I18N.t"} <= names


# --------------------------------------------------------------------------- the pins


@pytest.mark.parametrize("lang", sorted(PAGES))
def test_the_table_has_rows_to_check(lang: str) -> None:
    rows = wrapper_rows(read(PAGES[lang]))
    assert len(rows) >= 10, f"{rel(PAGES[lang])}: only {len(rows)} rows read"
    assert sum(len(files) for _name, files in rows) >= 15


@pytest.mark.parametrize("lang", sorted(PAGES))
def test_every_wrapper_in_the_table_is_registered_and_defined_in_its_files(
    lang: str,
) -> None:
    problems: list[str] = []
    for name, files in wrapper_rows(read(PAGES[lang])):
        if not JS_T_CALL_RE.search(f"{name}('a.b')"):
            problems.append(
                f"`{name}` is not recognised by the call-site regex of check_i18n_orphan_keys.py"
            )
        if not files:
            problems.append(f"`{name}` names no file")
        for path in files:
            try:
                source = read(source_file(path))
            except AssertionError as error:
                problems.append(f"`{name}`: {error}")
                continue
            if not defines(source, name):
                problems.append(f"`{name}` is not defined in {path}")
    assert not problems, f"{rel(PAGES[lang])}:\n  " + "\n  ".join(problems)


def test_both_pages_list_the_same_wrappers_in_the_same_files() -> None:
    en = dict(wrapper_rows(read(PAGES["en"])))
    zh = dict(wrapper_rows(read(PAGES["zh-CN"])))
    assert en == zh


def test_every_registered_wrapper_that_a_script_defines_is_in_the_table() -> None:
    listed = {name for name, _files in wrapper_rows(read(PAGES["en"]))}
    sources = {path: read(path) for path in script_files()}
    missing: dict[str, list[str]] = {}
    for name in sorted(registered_names() - listed):
        homes = [rel(path) for path, source in sources.items() if defines(source, name)]
        if homes:
            missing[name] = homes
    assert not missing, (
        "the regex recognises these wrappers and these files define them, but the "
        f"wrapper table of CONTRIBUTING does not list them: {missing}"
    )


@pytest.mark.parametrize("lang", sorted(PAGES))
def test_the_regex_block_is_the_regex_of_the_scanner(lang: str) -> None:
    block = regex_block(read(PAGES[lang]), REGEX_MARKERS[lang])
    assert PLACEHOLDER in block, "the block lost its placeholder name"
    assert block.replace(PLACEHOLDER, "") == JS_T_CALL_RE.pattern


def test_pointers_of_the_living_pages_name_things_their_file_defines() -> None:
    problems: list[str] = []
    seen = 0
    for page in living_docs():
        for path, name in pointers(read(page)):
            target = REPO / path
            if not target.is_file():
                problems.append(f"{rel(page)}: `{path}` is not a file of the repo")
                continue
            seen += 1
            source = read(target)
            found = (
                python_defines(source, name)
                if target.suffix == ".py"
                else defines(source, name)
            )
            if not found:
                problems.append(f"{rel(page)}: {path} does not define `{name}`")
    assert seen >= 10, f"only {seen} pointers read; the scanner stopped seeing them"
    assert not problems, "\n".join(problems)
