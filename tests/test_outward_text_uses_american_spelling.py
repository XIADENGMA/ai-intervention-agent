"""The text that readers see uses one spelling: American.

The code already uses ``normalize``, ``catalog`` and ``color`` as names. Prose that says
``normalisation`` or ``colour`` next to them makes a reader wonder if two things are meant.
This test scans the docs, the GitHub templates, the ``Makefile``, the scripts and the Python
scripts (comments and docstrings included) for the British forms that this repository once
had. It does not scan generated API pages (they copy the docstrings), the changelog (history),
tests, or the CSS and JavaScript comments.

The same files write the editor as "VS Code", never "VSCode", and write "frontend" and
"startup" in one form. Two names stay as they are, because they are the names that GitHub
shows for a workflow and a job. The Python tests and the Mocha tests of the extension write
"VS Code" too.

The Rust cutover removed the Python code that this file tested. The scan no longer lists the removed Python package. It reads the scripts, the VS Code sources and the files that stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent

BRITISH = re.compile(
    r"\b(?:"
    r"behaviour\w*|colour\w*|catalogue\w*|honour\w*|neighbour\w*|flavour\w*|artefact\w*"
    r"|favour\w*"
    r"|(?:normal|serial|initial|organ|recogn|summar|optim|minim|maxim|priorit|util|author"
    r"|local|synchron|visual|custom)is(?:e|ed|es|ing|ation|ations|er|ers|able)"
    r")\b",
    re.I,
)


def _files() -> list[Path]:
    patterns = [
        "README*.md",
        "docs/*.md",
        "docs/security/*.md",
        ".github/**/*.md",
        "packages/vscode/README*.md",
        "Makefile",
        "config.toml.default",
        "scripts/*.py",
        "scripts/*.mjs",
        ".github/ISSUE_TEMPLATE/*.yml",
    ]
    found: set[Path] = set()
    for pattern in patterns:
        found.update(path for path in REPO_ROOT.glob(pattern) if path.is_file())
    return sorted(found)


class TestTheScanSeesBritishWords:
    @pytest.mark.parametrize(
        "word",
        [
            "behaviour",
            "behavioural",
            "colour",
            "catalogue",
            "honoured",
            "neighbouring",
            "flavours",
            "artefacts",
            "normalisation",
            "serialised",
            "recognised",
            "initialising",
        ],
    )
    def test_the_pattern_flags(self, word: str) -> None:
        assert BRITISH.findall(f"the {word} here") == [word]

    @pytest.mark.parametrize(
        "word",
        [
            "behavior",
            "color",
            "catalog",
            "honored",
            "normalization",
            "serialized",
            "promise",
            "organic",
        ],
    )
    def test_the_pattern_leaves_american_words_alone(self, word: str) -> None:
        assert BRITISH.findall(f"the {word} here") == []

    def test_the_scan_reads_many_files(self) -> None:
        names = {path.name for path in _files()}
        assert {
            "Makefile",
            "CONTRIBUTING.md",
            "noise-levels.md",
            "check_locales.py",
        } <= names
        assert len(names) > 60


class TestOutwardTextUsesAmericanSpelling:
    def test_no_file_has_a_british_form(self) -> None:
        found: list[str] = []
        for path in _files():
            text = path.read_text(encoding="utf-8")
            for number, line in enumerate(text.splitlines(), 1):
                found.extend(
                    f"{path.relative_to(REPO_ROOT)}:{number}: {m.group(0)}"
                    for m in BRITISH.finditer(line)
                )
        assert found == [], "use the American spelling:\n" + "\n".join(found)


#: The name of the workflow and the name of the job. Renaming them renames the checks on GitHub.
GITHUB_NAMES = ("VSCode Extension (Lint/Test)", "Publish VSCode Extension to Open VSX")
NO_SPACE = re.compile(r"\bVSCode\b")
OTHER_FORMS = re.compile(r"\b(?:front-end|start-up)\b", re.I)


class TestTheEditorIsNamedVSCodeWithASpace:
    def test_the_pattern_flags_the_name_without_a_space(self) -> None:
        assert NO_SPACE.findall("the VSCode extension") == ["VSCode"]
        assert NO_SPACE.findall("the VS Code extension") == []
        assert NO_SPACE.findall("class VSCodeApiNotificationProvider") == []

    def test_no_file_writes_vscode_without_a_space(self) -> None:
        found: list[str] = []
        for path in _files():
            text = path.read_text(encoding="utf-8")
            for number, line in enumerate(text.splitlines(), 1):
                for name in GITHUB_NAMES:
                    line = line.replace(name, "")
                found.extend(
                    f"{path.relative_to(REPO_ROOT)}:{number}: {m.group(0)}"
                    for m in NO_SPACE.finditer(line)
                )
        assert found == [], 'write "VS Code":\n' + "\n".join(found)

    def test_no_test_file_writes_vscode_without_a_space(self) -> None:
        paths = sorted((REPO_ROOT / "tests").glob("*.py")) + sorted(
            (REPO_ROOT / "packages" / "vscode" / "test").glob("*.js")
        )
        assert len(paths) > 100
        found: list[str] = []
        for path in paths:
            if path.name == Path(__file__).name:
                continue
            text = path.read_text(encoding="utf-8")
            for number, line in enumerate(text.splitlines(), 1):
                found.extend(
                    f"{path.relative_to(REPO_ROOT)}:{number}: {m.group(0)}"
                    for m in NO_SPACE.finditer(line)
                )
        assert found == [], 'write "VS Code":\n' + "\n".join(found)

    def test_the_workflow_steps_and_the_config_comments_write_vscode_with_a_space(
        self,
    ) -> None:
        found: list[str] = []
        for path in sorted((REPO_ROOT / ".github" / "workflows").glob("*.yml")):
            for number, line in enumerate(path.read_text("utf-8").splitlines(), 1):
                # Only the names of steps. The names of workflows and jobs are the
                # names of the checks on GitHub, and they keep "VSCode".
                if line.lstrip().startswith("- name:") and NO_SPACE.search(line):
                    found.append(
                        f"{path.relative_to(REPO_ROOT)}:{number}: {line.strip()}"
                    )
        for name in (".gitattributes", "packages/vscode/.vscode-test.mjs"):
            path = REPO_ROOT / name
            for number, line in enumerate(path.read_text("utf-8").splitlines(), 1):
                if NO_SPACE.search(line):
                    found.append(f"{name}:{number}: {line.strip()}")
        assert found == [], 'write "VS Code":\n' + "\n".join(found)

    def test_the_chinese_text_says_extension_the_way_vs_code_does(self) -> None:
        # VS Code shows "扩展" in its Chinese interface and so does the manifest of the
        # extension. "插件" is the same thing under a second name. The keyword list of
        # ``audit_todo_status.py`` matches words in TODO.md and is not text for readers.
        paths: set[Path] = set()
        for pattern in (
            "README.zh-CN.md",
            "packages/vscode/README.zh-CN.md",
            "docs/*.zh-CN.md",
            "docs/security/*.zh-CN.md",
            ".github/*.zh-CN.md",
            ".github/workflows/*.yml",
            ".github/dependabot.yml",
            "scripts/*.py",
            "scripts/*.mjs",
            "packages/vscode/*.ts",
            "packages/vscode/test/*.js",
            "packages/vscode/locales/*.json",
            "packages/vscode/package.nls*.json",
            "src/ai_intervention_agent/static/locales/*.json",
        ):
            paths.update(path for path in REPO_ROOT.glob(pattern) if path.is_file())
        assert len(paths) > 100
        found = [
            f"{path.relative_to(REPO_ROOT)}:{number}: {line.strip()[:80]}"
            for path in sorted(paths)
            if path.name != "audit_todo_status.py"
            for number, line in enumerate(path.read_text("utf-8").splitlines(), 1)
            if "插件" in line
        ]
        assert found == [], 'write "扩展":\n' + "\n".join(found)

    def test_the_pattern_for_the_other_terms_flags_the_hyphenated_forms(self) -> None:
        assert OTHER_FORMS.findall("the Front-end at start-up") == [
            "Front-end",
            "start-up",
        ]
        assert OTHER_FORMS.findall("the frontend at startup") == []

    def test_no_file_hyphenates_frontend_or_startup(self) -> None:
        found: list[str] = []
        for path in _files():
            text = path.read_text(encoding="utf-8")
            for number, line in enumerate(text.splitlines(), 1):
                found.extend(
                    f"{path.relative_to(REPO_ROOT)}:{number}: {m.group(0)}"
                    for m in OTHER_FORMS.finditer(line)
                )
        assert found == [], 'write "frontend" and "startup":\n' + "\n".join(found)

    def test_the_two_github_names_are_still_the_names_in_the_workflows(self) -> None:
        workflows = REPO_ROOT / ".github" / "workflows"
        assert f"name: {GITHUB_NAMES[0]}" in (workflows / "vscode.yml").read_text(
            encoding="utf-8"
        )
        assert f"name: {GITHUB_NAMES[1]}" in (workflows / "release.yml").read_text(
            encoding="utf-8"
        )
