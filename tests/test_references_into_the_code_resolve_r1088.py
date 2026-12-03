"""Living comments and docs must point at real symbols and paths; scanners and behaviour tests enforce it.

Pinned rules:
* No line-number citations in pages or code comments (``file.py:123``, ``12:34:path`` fences).
  ``tests/`` docstrings are out of scope.
* Backticked repo paths in docs must exist under known top-level directories.
* ``web_ui.py`` and ``config_manager.py`` RLock rationales must match measured reentry depth.
* ``_classify_last_error`` docs must match what ``_send_single_notification`` stores in ``last_error``.

Scanners are unit-tested on small samples so a dead pin cannot pass silently.

The Rust cutover removed the Python code that this file tested. The checks that read the removed Python package are gone. The scans of paths and of symbols in the files that stay remain. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import fnmatch
import os
import re
import subprocess
from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parents[1]

#: What counts as a living document: where to look ...
DOC_GLOBS = (
    "README.md",
    "README.zh-CN.md",
    "docs/**/*.md",
    ".github/*.md",
    "packages/vscode/*.md",
    "scripts/*.md",
)

#: ... and what to leave out.  Each of these names things that used to exist, or were only
#: proposed, on purpose, so a name in them proves nothing about today.
RECORDS: tuple[tuple[str, str], ...] = (
    (r"packages/vscode/CHANGELOG", "history"),
    (r"docs/api(?:\.zh-CN)?/", "generated from the code"),
    (
        r"docs/contributor-guide-invariant-tests",
        "one row per test family, each naming what the family found",
    ),
    (
        r"docs/rust-rewrite/",
        "the port plan, the briefs and the inventory name files and switches that go",
    ),
)

#: Where the code that reads a switch lives.  ``tests/`` is left out on purpose.
CODE_ROOTS = (
    "src",
    "scripts",
    "packages/vscode",
    ".github",
    "config.toml.default",
    "pyproject.toml",
    "pytest.ini",
)
CODE_SUFFIXES = frozenset(
    {
        ".py",
        ".js",
        ".mjs",
        ".cjs",
        ".ts",
        ".toml",
        ".yml",
        ".yaml",
        ".html",
        ".sh",
        ".ini",
    }
)
#: Directories, by name, that hold what is built, installed or a test (a test would vouch for
#: itself).  Every hidden directory is left out too: virtualenvs, caches and the copy of VS Code
#: the extension's tests download into ``packages/vscode/.vscode-test``.  (``.github`` is read:
#: it is a root, which the walk starts in, and only the directories below a root are judged.)
SKIPPED_DIRS = frozenset({"node_modules", "dist", "out", "__pycache__", "test"})


def is_record(name: str) -> bool:
    return any(re.match(pattern, name) for pattern, _reason in RECORDS)


def living_docs() -> list[Path]:
    return sorted(
        {
            path
            for pattern in DOC_GLOBS
            for path in REPO.glob(pattern)
            if path.is_file() and not is_record(rel(path))
        }
    )


def rel(path: Path) -> str:
    return path.relative_to(REPO).as_posix()


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def is_skipped_dir(name: str) -> bool:
    return name in SKIPPED_DIRS or name.startswith(".")


def code_files(suffixes: frozenset[str], repo: Path = REPO) -> list[Path]:
    """The files of ``CODE_ROOTS`` under ``repo`` with one of ``suffixes``, by walking down from
    each root and not into a skipped directory; a root that is itself a file counts as it is."""
    found: list[Path] = []
    for root in CODE_ROOTS:
        base = repo / root
        if base.is_file():
            found.append(base)
            continue
        for current, directories, names in os.walk(base):
            directories[:] = sorted(d for d in directories if not is_skipped_dir(d))
            for name in sorted(names):
                path = Path(current, name)
                if path.suffix in suffixes and path.is_file():
                    found.append(path)
    return found


#: Directories, by name, that hold what is built or installed, for the walk that stands in for git.
WALK_SKIPPED_DIRS = frozenset({"node_modules", "dist", "out", "__pycache__"})


def walked_files(root: Path = REPO) -> list[str]:
    """Every file under ``root``, as a posix path, skipping build output and hidden directories
    (but not ``.github``)."""
    found: list[str] = []
    for current, directories, names in os.walk(root):
        directories[:] = sorted(
            d
            for d in directories
            if d not in WALK_SKIPPED_DIRS and (not d.startswith(".") or d == ".github")
        )
        found.extend(
            Path(current, name).relative_to(root).as_posix() for name in sorted(names)
        )
    return found


def repo_files(root: Path = REPO) -> list[str]:
    """The files git tracks or would add (not the ignored ones), as posix paths; a walk without git."""
    try:
        done = subprocess.run(
            [
                "git",
                "-C",
                str(root),
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ],
            capture_output=True,
            check=True,
            timeout=60,
        )
    except (OSError, subprocess.SubprocessError):
        return walked_files(root)
    names = [name for name in done.stdout.decode("utf-8").split("\0") if name]
    return sorted(name for name in names if (root / name).is_file()) or walked_files(
        root
    )


def directory_names(files: list[str]) -> frozenset[str]:
    """Every directory name that occurs in the paths of ``files``."""
    return frozenset(part for name in files for part in name.split("/")[:-1])


FILE_EXT = r"(?:py|pyi|js|mjs|cjs|ts|css|html|toml|ya?ml|json|md|sh|ini)"
#: ASCII word characters only: a name may be glued to Chinese text (``见server_feedback.py:206行``).
_W = "A-Za-z0-9_"
_NAME = rf"(?P<name>[{_W}.\-]+\.{FILE_EXT})"
_DIRS = rf"(?<![{_W}/.\-])(?:[{_W}.\-]+/)*"

#: ``server_feedback.py:206``, ``i18n.py:103-105``
COLON_REF = re.compile(rf"{_DIRS}{_NAME}:(?P<line>\d+)(?:[-\u2013]\d+)?(?![{_W}])")
#: ``main.css L7475``, ``extension.ts L166/L252``
L_REF = re.compile(rf"{_DIRS}{_NAME} +L(?P<line>\d+)(?![{_W}])")
#: ``app.js line 538``, ``app.js 第 538 行``, ``app.js 行 538``
WORD_REF = re.compile(rf"{_DIRS}{_NAME}[ ,]*(?:\u7b2c *|lines? |\u884c *)(?P<line>\d+)")
#: a fenced block opened as a code reference: three backticks, ``12:34:path``
FENCE_REF = re.compile(r"^ *```\d+:\d+:\S+", re.M)

LineRef = tuple[int, str]


def line_of(text: str, offset: int) -> int:
    return text.count("\n", 0, offset) + 1


def line_references(text: str, names: frozenset[str]) -> list[LineRef]:
    """Each citation of a source line in ``text``, as ``(line, the text as written)``: a file of the
    repo (its name is in ``names``) followed by a line number, or a fence opened as ``12:34:path``."""
    found: set[LineRef] = set()
    for pattern in (COLON_REF, L_REF, WORD_REF):
        for match in pattern.finditer(text):
            if match.group("name") in names:
                found.add((line_of(text, match.start()), match.group(0)))
    for match in FENCE_REF.finditer(text):
        found.add((line_of(text, match.start()), match.group(0).strip()))
    return sorted(found)


#: Libraries copied in from elsewhere (not all minified, so not told apart by name alone): their
#: comments are not ours to edit.
VENDORED = re.compile(
    r"(?:^|/)(?:(?:marked|prism|lottie)\.[^/]+|tex-mml-[a-z]+\.[^/]+)$"
    r"|/(?:mathjax|lottie|input/tex)/"
)

#: Comments in CSS/JSON and top-level build files are scanned too.
COMMENTED_SUFFIXES = frozenset(CODE_SUFFIXES | {".css", ".json"})
COMMENTED_TOP_LEVEL = (".pre-commit-config.yaml", "Makefile")


def is_ours(name: str) -> bool:
    return ".min." not in name and VENDORED.search(name) is None


def commented_files() -> list[Path]:
    """Code, config, and build files whose comments are scanned, minus minified and vendored files."""
    paths = [*code_files(COMMENTED_SUFFIXES)]
    paths.extend(REPO / name for name in COMMENTED_TOP_LEVEL if (REPO / name).is_file())
    return [path for path in paths if is_ours(rel(path))]


#: A directory name in a path a doc gives; ``.github`` is the one hidden directory a doc names.
_SEGMENT = rf"(?:\.github|[{_W}*\-][{_W}.*\-]*)"
PATH_REF = re.compile(
    rf"(?<![{_W}/.\-~$])((?:\.\./|\./)*(?:{_SEGMENT}/)+[{_W}*\-][{_W}.*\-]*\.{FILE_EXT})(?![{_W}/])"
)
SPAN = re.compile(r"`([^`\n]+)`")


def unfenced(text: str) -> str:
    """``text`` with the lines of fenced blocks (and the fences) emptied, so line numbers still match.
    What a block holds is commands and sample output, which other tests read."""
    kept: list[str] = []
    fenced = False
    for line in text.split("\n"):
        if line.lstrip().startswith(("```", "~~~")):
            fenced = not fenced
            kept.append("")
        else:
            kept.append("" if fenced else line)
    return "\n".join(kept)


def path_mentions(text: str) -> list[tuple[int, str]]:
    """The repo-looking paths a page puts in backticks outside fenced blocks, with their lines."""
    found: list[tuple[int, str]] = []
    for number, line in enumerate(unfenced(text).split("\n"), start=1):
        for span in SPAN.finditer(line):
            found.extend((number, m.group(1)) for m in PATH_REF.finditer(span.group(1)))
    return found


def resolves(
    mention: str, doc: Path, files: list[str], directories: frozenset[str]
) -> bool | None:
    """Whether a path mentioned in ``doc`` is a file git knows: as written from the repo root, as
    the tail of a path, or (``../`` first) relative to the page.  ``None`` when the path is not about
    the repo: its first directory is not one of the repo's (``dist/``, ``node_modules/``)."""
    written = mention.removeprefix("./")
    if written.startswith("../"):
        try:
            from_root = Path(os.path.normpath(doc.parent / written)).relative_to(REPO)
        except ValueError:
            return False
        written = from_root.as_posix()
    if written.split("/")[0] not in directories:
        return None
    return any(
        fnmatch.fnmatchcase(name, written) or fnmatch.fnmatchcase(name, f"*/{written}")
        for name in files
    )


# =========================================================================== (A) line references


class TestLineReferenceScanner:
    NAMES = frozenset({"server_feedback.py", "system.py", "app.js", "main.css"})

    @pytest.mark.parametrize(
        "text",
        [
            "see `server_feedback.py:206` for the loop",
            "src/ai_intervention_agent/server_feedback.py:206-210",
            "i18n.py:103-105 is not a repo file here but app.js:538 is",
            "web_ui_routes/system.py L445-489 had no coverage",
            "main.css L7475 / L7485",
            "app.js line 538 holds it",
            "app.js lines 538",
            "app.js \u7b2c 538 \u884c",
            "app.js\u7b2c538\u884c",
            "app.js \u884c 538",
            "app.js, line 538",
            "\u89c1server_feedback.py:206\u884c",
            "\u89c1app.js L538",
        ],
    )
    def test_a_citation_of_a_source_line_is_found(self, text: str) -> None:
        assert line_references(text, self.NAMES)

    @pytest.mark.parametrize(
        "text",
        [
            "app.js",
            "app.js alone is a name",
            "http://localhost:8080/api",
            "host.example.com:443",
            "unknown.py:12 is not a file of the repo",
            "server_feedback.py: no digits",
            "version 1.9.1 at 12:30",
            "the `app.js#L12` anchor of a permalink",
            "app.js has 12 lines",
            "an L7475 with no file before it",
            "myapp.js:12 is another file",
        ],
    )
    def test_text_that_is_not_a_citation_is_left_alone(self, text: str) -> None:
        assert line_references(text, self.NAMES) == []

    def test_a_fence_opened_as_a_code_reference_is_found_whatever_the_file(
        self,
    ) -> None:
        text = "text\n\n```1517:1534:packages/vscode/webview-ui.js\ncode\n```\n"
        assert line_references(text, frozenset()) == [
            (3, "```1517:1534:packages/vscode/webview-ui.js")
        ]
        assert line_references("```js\ncode\n```\n", frozenset()) == []
        assert line_references("```python title=x\ncode\n```\n", frozenset()) == []

    def test_the_line_and_the_text_are_reported(self) -> None:
        text = "one\ntwo `app.js:538`\nthree"
        assert line_references(text, self.NAMES) == [(2, "app.js:538")]

    def test_the_same_citation_is_reported_once(self) -> None:
        assert len(line_references("app.js:538 app.js:538", self.NAMES)) == 1


class TestVendoredFilesAreNotRead:
    @pytest.mark.parametrize(
        "name",
        [
            "src/ai_intervention_agent/static/js/marked.js",
            "src/ai_intervention_agent/static/js/prism.js",
            "src/ai_intervention_agent/static/js/tex-mml-chtml.js",
            "src/ai_intervention_agent/static/js/input/tex/extensions/mhchem.js",
            "src/ai_intervention_agent/static/css/prism.css",
            "packages/vscode/mathjax/tex-mml-svg.js",
            "packages/vscode/lottie/player.js",
            "packages/vscode/marked.min.js",
            "src/ai_intervention_agent/static/js/app.min.js",
        ],
    )
    def test_a_copied_in_or_minified_file_is_skipped(self, name: str) -> None:
        assert not is_ours(name)

    @pytest.mark.parametrize(
        "name",
        [
            "src/ai_intervention_agent/static/js/app.js",
            "src/ai_intervention_agent/static/js/markdown-view.js",
            "src/ai_intervention_agent/static/js/multi_task.js",
            "src/ai_intervention_agent/static/css/main.css",
            "packages/vscode/prism-bootstrap.js",
            "packages/vscode/webview-ui.js",
            "packages/vscode/extension.ts",
            "scripts/ci_gate.py",
        ],
    )
    def test_our_own_files_are_read(self, name: str) -> None:
        assert is_ours(name)


class TestNoSourceLineReferences:
    def test_no_living_page_and_no_code_comment_cites_a_source_line(self) -> None:
        names = frozenset(Path(name).name for name in repo_files())
        problems = [
            f"{rel(path)}:{line}: {cited}"
            for path in [*living_docs(), *commented_files()]
            for line, cited in line_references(read(path), names)
        ]
        assert not problems, (
            "a line number moves with the next edit; name the function, the constant or the "
            "section instead:\n" + "\n".join(problems)
        )


# =========================================================================== (D) repo paths in docs


class TestPathScanner:
    DOC = REPO / "docs" / "guide.md"
    FILES = [
        "tests/test_a.py",
        "scripts/ci_gate.py",
        "docs/workflow.md",
        "docs/api/index.md",
        ".github/SECURITY.md",
        ".github/workflows/test.yml",
        "src/ai_intervention_agent/static/js/app.js",
        "src/ai_intervention_agent/static/css/main.css",
        "src/ai_intervention_agent/static/css/prism.css",
    ]

    @staticmethod
    def mentions(text: str) -> list[str]:
        return [path for _line, path in path_mentions(text)]

    def test_a_path_in_backticks_is_found_with_its_line(self) -> None:
        assert path_mentions("x\nsee `tests/test_a.py` and `docs/b.md`.") == [
            (2, "tests/test_a.py"),
            (2, "docs/b.md"),
        ]

    def test_a_path_inside_a_command_in_backticks_is_found(self) -> None:
        assert self.mentions("run `uv run pytest tests/test_a.py -q`") == [
            "tests/test_a.py"
        ]

    def test_hidden_github_and_relative_paths_are_found(self) -> None:
        text = "`.github/workflows/test.yml`, `../.github/SECURITY.md`, `./docs/a.md`"
        assert self.mentions(text) == [
            ".github/workflows/test.yml",
            "../.github/SECURITY.md",
            "./docs/a.md",
        ]

    def test_globs_are_found(self) -> None:
        text = "`static/css/*.css`, `docs/**/*.md`, `tests/test_*_r1088.py`"
        assert self.mentions(text) == [
            "static/css/*.css",
            "docs/**/*.md",
            "tests/test_*_r1088.py",
        ]

    @pytest.mark.parametrize(
        "text",
        [
            "tests/test_a.py outside backticks",
            "`config.toml` has no directory",
            "`~/.config/aiia/config.toml` is the user's",
            "`/etc/aiia/config.toml` is absolute",
            "`$HOME/aiia/config.toml` is the user's",
            "`docs/<topic>.md` is a placeholder",
            "`docs/{a,b}.md` is a placeholder",
            "`docs/page` has no file extension",
            "`https://example.com/docs/page.md` is a URL",
            "`./config.toml` is relative to wherever the reader is",
        ],
    )
    def test_text_that_is_not_a_repo_path_is_left_alone(self, text: str) -> None:
        assert self.mentions(text) == []

    def test_fenced_blocks_are_not_read_and_line_numbers_still_match(self) -> None:
        text = (
            "a\n```bash\ncat tests/test_a.py\n```\n`docs/b.md`\n~~~\n`docs/c.md`\n~~~\n"
        )
        assert path_mentions(text) == [(5, "docs/b.md")]

    def test_a_file_of_the_repo_resolves_by_its_path_by_a_glob_and_by_its_tail(
        self,
    ) -> None:
        directories = directory_names(self.FILES)
        for mention in (
            "tests/test_a.py",
            "tests/test_*.py",
            "docs/**/*.md",
            ".github/workflows/test.yml",
            "static/css/*.css",
            "static/js/app.js",
            "css/main.css",
            "./scripts/ci_gate.py",
        ):
            assert resolves(mention, self.DOC, self.FILES, directories) is True, mention

    def test_a_file_the_repo_does_not_have_does_not_resolve(self) -> None:
        directories = directory_names(self.FILES)
        for mention in (
            "tests/test_b.py",
            "tests/test_retry_before_close_*.py",
            "scripts/check_unused_deps.py",
            "static/js/gone.js",
            "docs/missing.md",
        ):
            verdict = resolves(mention, self.DOC, self.FILES, directories)
            assert verdict is False, mention

    def test_a_path_relative_to_the_page_resolves_from_the_page(self) -> None:
        directories = directory_names(self.FILES)
        page = REPO / "docs" / "README.md"
        assert resolves("../.github/SECURITY.md", page, self.FILES, directories)
        missing = resolves("../.github/MISSING.md", page, self.FILES, directories)
        assert missing is False
        outside = resolves("../../x/y.md", page, self.FILES, directories)
        assert outside is False

    def test_a_path_about_somewhere_else_is_not_judged(self) -> None:
        directories = directory_names(self.FILES)
        for mention in (
            "dist/webview-bundle.js",
            "node_modules/pkg/index.js",
            ".vscode/settings.json",
        ):
            verdict = resolves(mention, self.DOC, self.FILES, directories)
            assert verdict is None, mention

    def test_the_directories_are_the_names_in_the_paths(self) -> None:
        assert directory_names(["a/b/c.py", "d.py", ".github/e.md"]) == {
            "a",
            "b",
            ".github",
        }


class TestGitFileListing:
    def test_without_git_the_walk_gives_the_same_kind_of_paths(self) -> None:
        walked = walked_files()
        assert "scripts/bump_version.py" in walked
        assert ".github/workflows/test.yml" in walked
        assert not any(name.startswith((".venv/", ".git/")) for name in walked)
        assert not any(
            "/node_modules/" in name or "/__pycache__/" in name for name in walked
        )
