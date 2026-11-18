"""The pages that other sites show use absolute targets, because those sites do not resolve relative ones.

``README.md`` is the PyPI project description. ``packages/vscode/README.md`` and
``packages/vscode/CHANGELOG.md`` are the description and the Changelog tab of the extension on Open VSX.
A relative link (``docs/architecture.md``) or image (``.github/assets/x.png``) opens fine on GitHub. On
PyPI it points at ``pypi.org/project/ai-intervention-agent/docs/architecture.md``, and on Open VSX at
``open-vsx.org/.github/SECURITY.md``: a dead end, and the logo and the screenshots do not load.

Absolute addresses of this repository keep working only while the file is where the address says. The
tests below check that each one points at a file (or directory) of the checkout, and that the
``#fragment`` of a Markdown target names a heading that is there. ``README.zh-CN.md`` is not shown on
those sites and keeps its relative links; the other guards cover them.
"""

from __future__ import annotations

import re
from pathlib import Path
from urllib.parse import unquote, urlsplit

import pytest

from tests.test_markdown_anchor_links_resolve_r910 import parse

REPO_ROOT = Path(__file__).resolve().parent.parent

# The pages another site shows: the PyPI description, and the Open VSX description and Changelog tab.
PUBLISHED_PAGES = (
    "README.md",
    "packages/vscode/README.md",
    "packages/vscode/CHANGELOG.md",
)

REPOSITORY = "xiadengma/ai-intervention-agent"
# (prefix of an address of this repository, whether it names a directory)
SELF_PREFIXES: tuple[tuple[str, bool], ...] = (
    (f"https://github.com/{REPOSITORY}/blob/main/", False),
    (f"https://github.com/{REPOSITORY}/tree/main/", True),
    (f"https://raw.githubusercontent.com/{REPOSITORY}/main/", False),
)

_ABSOLUTE = re.compile(r"^(?:https?://|mailto:|#)", re.IGNORECASE)
_INLINE_CODE = re.compile(r"`{2}.+?`{2}|`[^`]+?`")
_MARKDOWN_TARGET = re.compile(r"!?\[[^\]]*\]\(\s*([^)\s]+)")
_REFERENCE_DEFINITION = re.compile(r"^ {0,3}\[[^\]]+\]:\s*<?([^\s>]+)")
_HTML_TARGET = re.compile(r"""\b(?:href|src|srcset)\s*=\s*(?:"([^"]*)"|'([^']*)')""")


def targets(text: str) -> list[str]:
    """Every link, image, reference definition and ``srcset`` address of Markdown text, outside code."""
    found: list[str] = []
    in_fence = False
    for line in text.splitlines():
        if line.lstrip().startswith(("```", "~~~")):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        line = _INLINE_CODE.sub("", line)
        definition = _REFERENCE_DEFINITION.match(line)
        if definition:
            found.append(definition.group(1))
        found.extend(match.group(1) for match in _MARKDOWN_TARGET.finditer(line))
        for match in _HTML_TARGET.finditer(line):
            value = match.group(1) if match.group(1) is not None else match.group(2)
            # ``srcset`` may list several candidates: "a.png 1x, b.png 2x".
            found.extend(
                candidate.split()[0]
                for candidate in value.split(",")
                if candidate.strip()
            )
    return found


def repository_path(target: str) -> tuple[Path, bool] | None:
    """The checkout path an address of this repository stands for, or ``None``."""
    for prefix, is_directory in SELF_PREFIXES:
        if target.lower().startswith(prefix.lower()):
            relative = unquote(urlsplit(target[len(prefix) :]).path)
            return REPO_ROOT / relative, is_directory
    return None


def page_targets(name: str) -> list[str]:
    return targets((REPO_ROOT / name).read_text(encoding="utf-8"))


SELF_TARGETS = sorted(
    {
        (name, target)
        for name in PUBLISHED_PAGES
        for target in page_targets(name)
        if repository_path(target)
    }
)


class TestTheExtractor:
    def test_it_reads_markdown_links_and_images(self) -> None:
        text = (
            "See [a](docs/a.md) and ![b](img/b.png 'title') and [c](https://x.org/c)."
        )
        assert targets(text) == ["docs/a.md", "img/b.png", "https://x.org/c"]

    def test_it_reads_reference_definitions(self) -> None:
        text = "See [a][ref].\n\n[ref]: docs/a.md\n  [other]: <docs/b.md> 'Title'\n"
        assert targets(text) == ["docs/a.md", "docs/b.md"]

    def test_it_reads_html_attributes_and_srcset(self) -> None:
        text = (
            '<a href="./x.md"><img src="y.png" srcset="y.png 1x, z.png 2x"></a>\n'
            "<source srcset='w.png'>"
        )
        assert targets(text) == ["./x.md", "y.png", "y.png", "z.png", "w.png"]

    def test_it_skips_code(self) -> None:
        text = "A `[x](docs/x.md)` span.\n```\n[y](docs/y.md)\n```\n[z](docs/z.md)\n"
        assert targets(text) == ["docs/z.md"]

    def test_it_maps_an_address_of_the_repository_to_a_path(self) -> None:
        base = f"https://github.com/{REPOSITORY}/blob/main/"
        assert repository_path(base + "docs/a.md#x") == (REPO_ROOT / "docs/a.md", False)
        assert repository_path(f"https://github.com/{REPOSITORY}") is None
        assert repository_path("https://example.com/docs/a.md") is None


class TestEveryTargetIsAbsolute:
    def test_the_scan_found_the_links(self) -> None:
        assert len(page_targets("README.md")) >= 60
        assert len(page_targets("packages/vscode/README.md")) >= 4
        assert len(page_targets("packages/vscode/CHANGELOG.md")) >= 2
        assert len(SELF_TARGETS) >= 40

    @pytest.mark.parametrize("name", PUBLISHED_PAGES)
    def test_no_target_is_relative(self, name: str) -> None:
        relative = [t for t in page_targets(name) if not _ABSOLUTE.match(t)]
        assert relative == [], (
            f"{name} is shown by PyPI or Open VSX, which do not resolve relative targets: write "
            "https://github.com/xiadengma/ai-intervention-agent/blob/main/<path> for a link and "
            "https://raw.githubusercontent.com/xiadengma/ai-intervention-agent/main/<path> "
            "for an image"
        )


class TestEveryAddressOfThisRepositoryIsRight:
    @pytest.mark.parametrize(
        ("name", "target"),
        SELF_TARGETS,
        ids=[f"{name}::{target[-60:]}" for name, target in SELF_TARGETS],
    )
    def test_the_path_exists(self, name: str, target: str) -> None:
        resolved = repository_path(target)
        assert resolved is not None
        path, is_directory = resolved
        assert path.is_dir() if is_directory else path.is_file(), (
            f"{name}: {target} points at {path.relative_to(REPO_ROOT)}, "
            "which is not in the checkout"
        )

    def test_a_fragment_names_a_heading_of_the_target(self) -> None:
        checked = 0
        for name, target in SELF_TARGETS:
            fragment = unquote(urlsplit(target).fragment)
            resolved = repository_path(target)
            assert resolved is not None
            path, _ = resolved
            if not fragment or path.suffix != ".md" or not path.is_file():
                continue
            checked += 1
            anchors = parse(path.read_text(encoding="utf-8")).anchors
            assert fragment in anchors, (
                f"{name}: {target}: {path.relative_to(REPO_ROOT)} "
                f"has no heading that gives #{fragment}"
            )
        assert checked >= 1
