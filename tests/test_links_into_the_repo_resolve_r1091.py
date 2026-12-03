"""Absolute links into this repository from product code or pages must resolve.

Complements relative Markdown link tests: checks ``https://github.com/.../blob/main/...`` and
``{github_url}...`` in docs, templates and Rust sources. Paths must exist on ``main``; Markdown
fragments must match a heading or id (or README rules). GitHub UI pages (issues, releases, …)
are out of scope.

After the cutover the Python product is gone, so the check of the served ``/apidocs/`` page is
gone with it. The Rust crate has its own tests for that page.
"""

from __future__ import annotations

import re
import subprocess
from collections.abc import Callable
from pathlib import Path
from urllib.parse import unquote

import pytest

from tests.test_markdown_anchor_links_resolve_r910 import parse

REPO = Path(__file__).resolve().parent.parent


def repo_files(root: Path = REPO) -> list[str]:
    """The files git tracks or would add (not the ignored ones), as posix paths."""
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
    names = [name for name in done.stdout.decode("utf-8").split("\0") if name]
    return sorted(name for name in names if (root / name).is_file())


#: where a link may name a path: the rest of the address up to a quote, a bracket or a space
TAIL = r"(?P<tail>/[^\s\"'`<>)\]\\#]*)?(?:#(?P<fragment>[^\s\"'`<>)\]\\]*))?"
ABSOLUTE = re.compile(
    r"https://github\.com/(?i:xiadengma)/ai-intervention-agent" + TAIL
)
TEMPLATED = re.compile(
    r"(?:\{\{\s*github_url\s*\}\}|\{github_url\}|\$\{\s*github_?url\s*\}|\{GITHUB_URL\}"
    r"|GITHUB_URL\s*\+\s*[\"'])" + TAIL,
    re.IGNORECASE,
)

#: pages of GitHub itself that no file of the repository stands behind
GITHUB_PAGES = frozenset(
    {
        "issues",
        "pull",
        "pulls",
        "releases",
        "actions",
        "security",
        "discussions",
        "compare",
        "commit",
        "commits",
        "labels",
        "settings",
        "network",
        "stargazers",
        "graphs",
        "wiki",
        "tags",
        "branches",
        "new",
    }
)

#: text that is history or synthetic, not a link a reader is given today
SKIPPED_PREFIXES = (
    "CHANGELOG.md",
    "packages/vscode/CHANGELOG.md",
    "docs/code-reviews/",
    "tests/",
    "node_modules/",
    "packages/vscode/node_modules/",
    "packages/vscode/.vscode-test/",
    "dist/",
    "packages/vscode/dist/",
    "uv.lock",
    "package-lock.json",
)
SKIPPED_SUFFIXES = (
    ".png",
    ".ico",
    ".jpg",
    ".gz",
    ".br",
    ".woff2",
    ".svg",
    ".lock",
    ".min.js",
    ".min.css",
    ".vsix",
    ".map",
)


class Link:
    def __init__(self, source: str, tail: str, fragment: str) -> None:
        self.source = source
        self.tail = tail.rstrip(".,;:!?")
        self.fragment = fragment.rstrip(".,;:!?")

    def __repr__(self) -> str:
        return f"{self.source}: {self.tail or '/'}{'#' + self.fragment if self.fragment else ''}"


def links_of(source: str, text: str) -> list[Link]:
    found = []
    for pattern in (ABSOLUTE, TEMPLATED):
        for match in pattern.finditer(text):
            found.append(
                Link(source, match.group("tail") or "", match.group("fragment") or "")
            )
    return found


def scanned_files() -> list[str]:
    return [
        name
        for name in repo_files(REPO)
        if not name.startswith(SKIPPED_PREFIXES) and not name.endswith(SKIPPED_SUFFIXES)
    ]


def collect_links() -> list[Link]:
    found: list[Link] = []
    for name in scanned_files():
        try:
            text = (REPO / name).read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        found.extend(links_of(name, text))
    return found


class Repository:
    """The files git knows, and the anchors of their Markdown pages."""

    def __init__(
        self,
        files: list[str],
        read: Callable[[str], str],
    ) -> None:
        self.files = frozenset(files)
        self.directories = frozenset(
            "/".join(name.split("/")[:depth])
            for name in files
            for depth in range(1, len(name.split("/")))
        )
        self.read = read
        self._anchors: dict[str, set[str]] = {}

    def anchors(self, path: str) -> set[str]:
        if path not in self._anchors:
            self._anchors[path] = parse(self.read(path)).anchors
        return self._anchors[path]

    def problem(self, link: Link) -> str | None:
        tail, fragment = link.tail.rstrip("/"), link.fragment
        if not tail:  # the page of the repository: the README under it
            if fragment in ("", "readme") or fragment in self.anchors("README.md"):
                return None
            return f"#{fragment}: the README has no heading or id that gives it"
        match = re.fullmatch(r"/(blob|tree)/([^/]+)/(.+)", tail)
        if match is None:
            first = tail.split("/")[1]
            if first in GITHUB_PAGES:
                return None
            return f"{tail}: not a page of GitHub and not a path of the repository"
        kind, branch, raw_path = match.groups()
        path = unquote(raw_path)
        if branch != "main":
            return f"branch {branch}: the branch of the repository is main"
        known = self.files if kind == "blob" else self.directories
        if path not in known:
            return (
                f"{path}: git knows no such {'file' if kind == 'blob' else 'directory'}"
            )
        if fragment:
            if kind == "tree" or not path.endswith(".md"):
                return f"#{fragment}: only a Markdown page has anchors, {path} has none"
            if fragment not in self.anchors(path):
                return f"#{fragment}: {path} has no heading or id that gives it"
        return None


@pytest.fixture(scope="module")
def repository() -> Repository:
    return Repository(repo_files(REPO), lambda path: (REPO / path).read_text("utf-8"))


@pytest.fixture(scope="module")
def links() -> list[Link]:
    return collect_links()


class TestEveryLinkIntoTheRepositoryLandsOnSomething:
    def test_no_link_points_at_a_file_or_anchor_that_is_not_there(
        self, links: list[Link], repository: Repository
    ) -> None:
        broken = [
            f"{link!r} - {problem}"
            for link in links
            if (problem := repository.problem(link))
        ]
        assert broken == [], (
            "a link into the repository must name a file git knows (blob/main/...) and an anchor "
            "its page gives; a link to a heading that is not there opens the top of the page"
        )

    def test_the_scan_is_not_empty(self, links: list[Link]) -> None:
        assert len(links) >= 8
        assert any(link.source.endswith(".rs") for link in links), (
            "the links the Rust crate builds are scanned too"
        )
        assert any(link.source.endswith(".html") for link in links)
        assert any(link.tail.startswith("/blob/main/") for link in links)


class TestTheCheckerFlagsWhatIsWrong:
    FILES = [
        "README.md",
        "docs/api/index.md",
        "docs/guide.md",
        "src/pkg/mod.py",
    ]
    PAGES = {
        "README.md": "# AIIA\n\n## Quick start\n",
        "docs/guide.md": '# Guide\n\n## Setup\n\n<a id="manual"></a>\n',
    }

    def repository(self) -> Repository:
        return Repository(self.FILES, lambda path: self.PAGES.get(path, "# Page\n"))

    def problem(self, tail: str, fragment: str = "") -> str | None:
        return self.repository().problem(Link("x", tail, fragment))

    def test_a_file_that_exists_passes(self) -> None:
        assert self.problem("/blob/main/docs/api/index.md") is None
        assert self.problem("/blob/main/src/pkg/mod.py") is None

    def test_a_file_that_is_missing_is_found(self) -> None:
        assert "git knows no such file" in str(self.problem("/blob/main/docs/gone.md"))

    def test_a_directory_is_a_tree_not_a_blob(self) -> None:
        assert self.problem("/tree/main/docs/api") is None
        assert self.problem("/tree/main/src") is None
        assert "no such file" in str(self.problem("/blob/main/docs/api"))
        assert "no such directory" in str(self.problem("/tree/main/nowhere"))

    def test_another_branch_is_found(self) -> None:
        assert "branch master" in str(self.problem("/blob/master/README.md"))

    def test_the_anchor_of_a_heading_passes_and_a_missing_one_is_found(self) -> None:
        assert self.problem("/blob/main/docs/guide.md", "setup") is None
        assert self.problem("/blob/main/docs/guide.md", "manual") is None
        assert "no heading or id" in str(
            self.problem("/blob/main/docs/guide.md", "nope")
        )

    def test_a_file_that_is_not_markdown_has_no_anchors(self) -> None:
        assert "only a Markdown page" in str(
            self.problem("/blob/main/src/pkg/mod.py", "L10")
        )

    def test_the_page_of_the_repository_takes_readme_and_the_headings_of_the_readme(
        self,
    ) -> None:
        assert self.problem("", "readme") is None
        assert self.problem("", "quick-start") is None
        assert self.problem("") is None
        assert "README has no heading" in str(self.problem("", "api-docs"))

    def test_the_pages_of_github_are_left_alone(self) -> None:
        assert self.problem("/issues/new") is None
        assert self.problem("/security/advisories/new") is None
        assert "not a page of GitHub" in str(self.problem("/elsewhere/page"))

    def test_trailing_punctuation_of_a_sentence_is_not_part_of_the_path(self) -> None:
        found = links_of(
            "x",
            "see https://github.com/XIADENGMA/ai-intervention-agent/blob/main/docs/guide.md. "
            "Or https://github.com/xiadengma/ai-intervention-agent/blob/main/docs/guide.md#setup, "
            "or (https://github.com/xiadengma/ai-intervention-agent/tree/main/docs).",
        )
        assert [(item.tail, item.fragment) for item in found] == [
            ("/blob/main/docs/guide.md", ""),
            ("/blob/main/docs/guide.md", "setup"),
            ("/tree/main/docs", ""),
        ]

    def test_the_forms_the_code_builds_are_read(self) -> None:
        text = (
            '<a href="{github_url}#api-docs">x</a> '
            '<a href="{{ github_url }}/blob/main/docs/guide.md#setup">y</a> '
            'url = GITHUB_URL + "/tree/main/docs"'
        )
        found = [(item.tail, item.fragment) for item in links_of("x", text)]
        assert ("", "api-docs") in found
        assert ("/blob/main/docs/guide.md", "setup") in found
        assert ("/tree/main/docs", "") in found
