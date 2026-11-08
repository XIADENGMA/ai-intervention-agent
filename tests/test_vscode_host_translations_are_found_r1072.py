"""R1072: VS Code finds the extension's own translations, and they cover every host string.

VS Code lower-cases the display language before it looks for the files of an extension
(``zh-CN`` becomes ``zh-cn``): the strings of the manifest come from
``package.nls.<language>.json`` and the strings of ``vscode.l10n.t`` from
``l10n/bundle.l10n.<language>.json``.  The extension shipped ``package.nls.zh-CN.json`` and
``l10n/bundle.l10n.zh-CN.json``.  macOS and Windows ignore the case of a file name, so the files
were found there; on Linux, and on a Linux machine reached through Remote-SSH, WSL or a container
(where the extension host runs), they were not, and every command title, setting description and
message of the host stayed English for a Chinese user.

Measured on VS Code 1.110.0 on a case-sensitive volume with the official Simplified Chinese
language pack (``vscode.env.language == "zh-cn"``)::

    package.nls.zh-CN.json  + l10n/bundle.l10n.zh-CN.json  ->  English title, English message
    package.nls.zh-cn.json  + l10n/bundle.l10n.zh-cn.json  ->  Chinese title, Chinese message

Nothing in the repository could have caught it.  ``check_locales.py`` asks ``Path.exists()``,
which does not tell ``zh-CN`` from ``zh-cn`` on the machines the project is developed on, and
the packaging lists, which are plain strings, matched the wrong name just as well.  No test
compared the bundles of the host strings at all, and looking at them turned up a second gap: the
message of ``webview.ts`` shown when the config file cannot be opened had no entry in either
bundle, so it could never be translated.

Pattern D: bilingual locale parity, extended to the files VS Code reads by name.  File names are
read with ``os.listdir`` here, never with ``Path.exists()``, so the case is compared exactly on
every platform.
"""

from __future__ import annotations

import json
import os
import re
from collections.abc import Iterator
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
VSCODE = ROOT / "packages" / "vscode"
L10N = VSCODE / "l10n"
PACKAGE_JSON = VSCODE / "package.json"
VSIX_SCRIPT = ROOT / "scripts" / "package_vscode_vsix.mjs"
CHECK_LOCALES = ROOT / "scripts" / "check_locales.py"
THIS_FILE = Path(__file__).resolve()

NLS_NAME = re.compile(r"package\.nls(?:\.(?P<tag>[^.]+))?\.json")
BUNDLE_NAME = re.compile(r"bundle\.l10n(?:\.(?P<tag>[^.]+))?\.json")

#: A language tag as VS Code looks for it: it has already been lower-cased.
LANGUAGE_TAG = re.compile(r"[a-z]+(?:-[a-z0-9]+)*")

#: ``package.nls.zh-CN.json``, ``bundle.l10n.zh-TW.json`` ...: a tag with an upper-case letter.
MIXED_CASE_FILE = re.compile(
    r"(?:package\.nls|bundle\.l10n)\.(?=[A-Za-z0-9-]*[A-Z])[A-Za-z0-9-]+\.json"
)

#: The first argument of every ``vscode.l10n.t(...)`` call that is a plain string.
L10N_CALL = re.compile(r"l10n\s*\.\s*t\s*\(")
L10N_LITERAL_CALL = re.compile(
    r"l10n\s*\.\s*t\s*\(\s*(?P<quote>['\"`])(?P<text>(?:\\.|(?!(?P=quote)).)*)(?P=quote)",
    re.DOTALL,
)
PLACEHOLDER = re.compile(r"\{\d+\}")

#: Where a stale mention of a mixed-case file name could still be.
SCANNED_ROOTS = ("scripts", "tests", "docs", ".github", "src", "packages/vscode")
SCANNED_SUFFIXES = {
    ".py",
    ".mjs",
    ".js",
    ".ts",
    ".json",
    ".md",
    ".yml",
    ".yaml",
    ".toml",
}
SKIPPED_DIRS = {
    "node_modules",
    "dist",
    ".vscode-test",
    "out",
    "__pycache__",
    ".venv",
    ".git",
    "static",
}


def _names(directory: Path, pattern: re.Pattern[str]) -> list[str]:
    """The file names in ``directory`` that match, read with their exact case."""
    return sorted(name for name in os.listdir(directory) if pattern.fullmatch(name))


NLS_FILES = _names(VSCODE, NLS_NAME)
BUNDLE_FILES = _names(L10N, BUNDLE_NAME)
TRANSLATED_NLS = [name for name in NLS_FILES if name != "package.nls.json"]
TRANSLATED_BUNDLES = [name for name in BUNDLE_FILES if name != "bundle.l10n.json"]


def _load(path: Path) -> dict[str, str]:
    return json.loads(path.read_text(encoding="utf-8"))


def _tag(name: str) -> str:
    for pattern in (NLS_NAME, BUNDLE_NAME):
        match = pattern.fullmatch(name)
        if match:
            return match["tag"]
    raise AssertionError(name)


def _unescape(text: str) -> str:
    """The value of the text between the quotes of a JS string literal (simple escapes)."""
    simple = {"n": "\n", "t": "\t", "r": "\r"}
    return re.sub(r"\\(.)", lambda m: simple.get(m.group(1), m.group(1)), text)


def _host_sources() -> list[Path]:
    return sorted(
        path for path in VSCODE.glob("*.ts") if not path.name.endswith(".d.ts")
    )


def _call_sites() -> tuple[int, dict[str, list[str]]]:
    """(how many ``l10n.t(`` calls there are, string -> the files that pass it)."""
    calls = 0
    literals: dict[str, list[str]] = {}
    for path in _host_sources():
        source = path.read_text(encoding="utf-8")
        calls += len(L10N_CALL.findall(source))
        for match in L10N_LITERAL_CALL.finditer(source):
            if match["quote"] == "`" and "${" in match["text"]:
                continue
            literals.setdefault(_unescape(match["text"]), []).append(path.name)
    return calls, literals


def _scanned_files() -> Iterator[Path]:
    for relative in SCANNED_ROOTS:
        base = ROOT / relative
        for directory, subdirectories, names in os.walk(base):
            subdirectories[:] = [d for d in subdirectories if d not in SKIPPED_DIRS]
            for name in names:
                path = Path(directory) / name
                if path.suffix not in SCANNED_SUFFIXES:
                    continue
                if path == THIS_FILE or name.startswith("CHANGELOG"):
                    continue
                yield path


class TestFileNames:
    """VS Code lower-cases the language, so the tag in a file name has to be lower case."""

    def test_the_two_kinds_of_files_are_found(self) -> None:
        assert "package.nls.json" in NLS_FILES
        assert "bundle.l10n.json" in BUNDLE_FILES
        assert TRANSLATED_NLS, "no translated manifest strings at all"
        assert TRANSLATED_BUNDLES, "no translated host strings at all"

    def test_chinese_is_shipped_under_the_name_vs_code_looks_for(self) -> None:
        assert "package.nls.zh-cn.json" in NLS_FILES
        assert "bundle.l10n.zh-cn.json" in BUNDLE_FILES

    @pytest.mark.parametrize("name", TRANSLATED_NLS + TRANSLATED_BUNDLES)
    def test_the_language_tag_is_lower_case(self, name: str) -> None:
        tag = _tag(name)
        assert LANGUAGE_TAG.fullmatch(tag), (
            f"{name}: VS Code lower-cases the display language ('zh-CN' -> 'zh-cn') and then "
            f"looks for a file with that exact name; a file named with {tag!r} is never found "
            "on a case-sensitive file system (Linux, Remote-SSH, WSL, containers). "
            f"Rename it to {name.replace(tag, tag.lower())!r}."
        )

    def test_nothing_in_the_repository_still_names_a_mixed_case_file(self) -> None:
        stale: list[str] = []
        for path in _scanned_files():
            try:
                text = path.read_text(encoding="utf-8")
            except (UnicodeDecodeError, OSError):
                continue
            for match in MIXED_CASE_FILE.finditer(text):
                stale.append(f"{path.relative_to(ROOT).as_posix()}: {match.group(0)}")
        assert not stale, (
            "a file name with an upper-case language tag is mentioned (VS Code looks for the "
            "lower-case name):\n  " + "\n  ".join(sorted(stale))
        )


class TestEveryoneNamesTheSameFiles:
    """The manifest, the VSIX script and the locale check all list the files by exact name."""

    def test_package_json_lists_every_manifest_strings_file(self) -> None:
        listed = json.loads(PACKAGE_JSON.read_text(encoding="utf-8"))["files"]
        assert sorted(name for name in listed if NLS_NAME.fullmatch(name)) == NLS_FILES
        assert "l10n/**" in listed, "the host bundles travel as the l10n/ directory"

    def test_the_vsix_script_lists_every_manifest_strings_file(self) -> None:
        text = VSIX_SCRIPT.read_text(encoding="utf-8")
        names = sorted(re.findall(r'"(package\.nls[^"/]*)"', text))
        assert names == NLS_FILES
        assert '"l10n"' in text, "the host bundles travel as the l10n/ directory"

    @pytest.mark.parametrize("name", TRANSLATED_NLS)
    def test_check_locales_reads_every_translated_manifest_strings_file(
        self, name: str
    ) -> None:
        text = CHECK_LOCALES.read_text(encoding="utf-8")
        assert f'"{name}"' in text, (
            f"scripts/check_locales.py does not name {name}; its keys are not compared with "
            "package.nls.json"
        )


class TestTheBundlesCoverEveryString:
    """A string that is not in a bundle stays English; one that is only in one bundle drifts."""

    @pytest.mark.parametrize("name", TRANSLATED_NLS)
    def test_manifest_strings_have_the_keys_of_the_english_file(
        self, name: str
    ) -> None:
        english = _load(VSCODE / "package.nls.json")
        translated = _load(VSCODE / name)
        assert sorted(set(english) - set(translated)) == [], f"{name} lacks keys"
        assert sorted(set(translated) - set(english)) == [], f"{name} has extra keys"

    @pytest.mark.parametrize("name", TRANSLATED_BUNDLES)
    def test_host_strings_have_the_keys_of_the_english_bundle(self, name: str) -> None:
        english = _load(L10N / "bundle.l10n.json")
        translated = _load(L10N / name)
        assert sorted(set(english) - set(translated)) == [], f"{name} lacks strings"
        assert sorted(set(translated) - set(english)) == [], f"{name} has extra strings"

    @pytest.mark.parametrize("name", TRANSLATED_BUNDLES)
    def test_a_translation_keeps_the_placeholders_of_its_string(
        self, name: str
    ) -> None:
        translated = _load(L10N / name)
        broken = {
            key: value
            for key, value in translated.items()
            if sorted(PLACEHOLDER.findall(key)) != sorted(PLACEHOLDER.findall(value))
        }
        assert broken == {}, f"{name}: the placeholders differ from the string's own"

    def test_the_english_bundle_maps_each_string_to_itself(self) -> None:
        english = _load(L10N / "bundle.l10n.json")
        assert {k: v for k, v in english.items() if k != v} == {}, (
            "VS Code shows the key itself when no bundle matches, so the English bundle must "
            "say the same"
        )

    def test_every_call_passes_a_string_literal(self) -> None:
        calls, literals = _call_sites()
        found = sum(len(files) for files in literals.values())
        assert calls > 0
        assert found == calls, (
            f"{calls - found} of the {calls} vscode.l10n.t(...) calls do not start with a "
            "plain string literal: its text cannot be looked up in the bundle, or listed here"
        )

    def test_every_string_the_host_shows_is_in_the_bundle(self) -> None:
        _, literals = _call_sites()
        english = _load(L10N / "bundle.l10n.json")
        missing = {
            text: files for text, files in literals.items() if text not in english
        }
        assert missing == {}, (
            "these strings are passed to vscode.l10n.t but have no entry in "
            "l10n/bundle.l10n.json (nor in the translated bundles), so they stay English"
        )

    def test_every_string_of_the_bundle_is_shown_by_the_host(self) -> None:
        _, literals = _call_sites()
        english = _load(L10N / "bundle.l10n.json")
        unused = sorted(key for key in english if key not in literals)
        assert unused == [], "bundle entries no vscode.l10n.t call passes"
