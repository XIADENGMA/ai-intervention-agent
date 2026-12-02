"""Find the statements of the user-facing documents that the cutover makes false.

Two sources decide that a line is false.

- A path or a file name in the line. The line names a file that `files.tsv` removes, or a test
  that `tests.tsv` drops or replaces. A bare name such as `app.js` resolves to the file of the
  Web UI, not to the copy in the extension, unless the line spells out `packages/vscode`.
- A rule of `docs-rules.tsv`. A rule is a regular expression and one line of advice. It names
  the Python product, the Python install routes and the Python tools that go. A rule whose name
  starts with `generic-` applies only to a line that no file name and no other rule explained.

`docs-skip.tsv` lists lines that a rule hits and that stay true. It is keyed by file and a piece
of the line, so a line that moves keeps its entry. The file `*` means every document. The script reads the three tables and writes
`docs.md`. It never edits a document.
"""

from __future__ import annotations

import re
from collections import Counter, defaultdict
from dataclasses import dataclass
from pathlib import Path

import files as files_module
from repo import Repo
from tsv import read_table

# The documents of the brief: the READMEs, everything under docs/ and the extension READMEs.
BRIEF_PREFIXES = ("docs/",)
BRIEF_FILES = ("README.md", "README.zh-CN.md")
BRIEF_EXCLUDED = ("docs/api/", "docs/api.zh-CN/", "docs/rust-rewrite/")
# Documents outside the brief that carry the same kind of statement.
OTHER_FILES = ("scripts/README.md", "tools/ui-dev/README.md")
OTHER_PREFIXES = (".github/",)

TOKEN = re.compile(
    r"(?<![\w/.-])((?:[\w.-]+/)*[\w.-]+\.(?:py|js|mjs|ts|css|html|toml|lock|json|sh|yml|"
    r"yaml|ini|cff|md|in|tsv|br|gz))(?![\w])"
)
EXCERPT = 300


@dataclass(frozen=True)
class Finding:
    """One line that the cutover makes false."""

    file: str
    line: int
    text: str
    advice: str


@dataclass(frozen=True)
class Rule:
    name: str
    regex: re.Pattern[str]
    advice: str


def is_brief(path: str) -> bool:
    """True for a document that the brief names."""
    if path in BRIEF_FILES:
        return True
    if path.startswith("packages/vscode/README"):
        return True
    if path.startswith(BRIEF_EXCLUDED):
        return False
    return path.startswith(BRIEF_PREFIXES) and path.endswith(".md")


def documents(index: Repo) -> list[str]:
    """The documents to scan, the brief first."""
    brief = [name for name in index.files if is_brief(name)]
    other = [
        name
        for name in index.files
        if name not in brief
        and (
            name in OTHER_FILES
            or (name.startswith(OTHER_PREFIXES) and name.endswith((".md", ".yml")))
        )
        and "/workflows/" not in name
        and name != ".github/dependabot.yml"
        and name != ".github/release.yml"
    ]
    return sorted(brief) + sorted(other)


def load_rules(path: Path) -> list[Rule]:
    return [
        Rule(row["rule"], re.compile(row["pattern"]), row["advice"])
        for row in read_table(path)
    ]


def load_skips(path: Path) -> list[tuple[str, str]]:
    if not path.is_file():
        return []
    return [(row["file"], row["contains"]) for row in read_table(path)]


class Resolver:
    """Turns a file name found in a line into a verdict from `files.tsv` or `tests.tsv`."""

    def __init__(
        self,
        index: Repo,
        rules: list[files_module.Rule],
        tests: list[dict[str, str]],
    ) -> None:
        self.index = index
        self.rules = rules
        self.tests = {row["file"]: row for row in tests}
        self.suffixes: dict[str, list[str]] = defaultdict(list)
        for name in index.files:
            parts = name.split("/")
            for start in range(len(parts)):
                self.suffixes["/".join(parts[start:])].append(name)

    def candidates(self, token: str, line: str) -> list[str]:
        """The tracked paths that a token can mean."""
        if token in self.index.file_set:
            return [token]
        found = self.suffixes.get(token, [])
        if "/" in token:
            return found
        names = [name for name in found if not name.startswith("packages/vscode/")]
        if "packages/vscode" in line or ("VS Code" in line and not names):
            return found
        return names

    def verdict(self, token: str, line: str) -> str | None:
        """Advice when the token names something that goes, else None."""
        found = self.candidates(token, line)
        if not found:
            return None
        advice = [self._one(token, name) for name in found]
        if any(item is None for item in advice):
            return None
        return advice[0]

    def _one(self, token: str, path: str) -> str | None:
        if path.startswith("tests/"):
            return self._test(token, path)
        for rule in self.rules:
            if rule.matches(path):
                if rule.action != "remove":
                    return None
                if rule.replacement.startswith("none"):
                    return f"`{token}` is removed. Drop the mention."
                return f"`{token}` is removed. Name {_paths(rule.replacement)} instead."
        return None

    def _test(self, token: str, path: str) -> str | None:
        row = self.tests.get(path)
        if row is None or row["fate"] not in (
            "drop-with-python",
            "drop-with-js",
            "port-to-rust",
        ):
            return None
        cover = [
            item for item in row["covered_by"].split(";") if item and item != "none"
        ]
        if cover:
            return f"`{token}` goes. Name `{_artifact(cover[0])}` instead."
        return (
            f"`{token}` goes. No Rust test or scenario locks it yet. Drop the mention."
        )


def _paths(replacement: str) -> str:
    """The replacement column as prose: paths go into code spans, other text stays."""
    pieces = [piece.strip() for piece in replacement.split(";") if piece.strip()]
    quoted = [
        f"`{piece}`" if re.fullmatch(r"[\w./{}*-]+", piece) else piece
        for piece in pieces
    ]
    return ", ".join(quoted)


def _artifact(token: str) -> str:
    kind, _, name = token.partition(":")
    return {
        "vector": f"contract/vectors/{name}.json",
        "scenario": f"contract/scenarios/{name}.json",
        "mcp": f"contract/mcp/{name}.json",
        "rust": name,
    }.get(kind, token)


def scan(
    root: Path,
    index: Repo,
    resolver: Resolver,
    rules: list[Rule],
    skips: list[tuple[str, str]],
) -> list[Finding]:
    """Every false statement of every document."""
    found: list[Finding] = []
    for name in documents(index):
        text = (root / name).read_text(encoding="utf-8")
        for number, line in enumerate(text.splitlines(), start=1):
            if any(file in (name, "*") and part in line for file, part in skips):
                continue
            advice: list[str] = []
            for match in TOKEN.finditer(line):
                item = resolver.verdict(match.group(1), line)
                if item and item not in advice:
                    advice.append(item)
            for rule in rules:
                if rule.name.startswith("generic-"):
                    continue
                if rule.regex.search(line) and rule.advice not in advice:
                    advice.append(rule.advice)
            if not advice:
                advice = [
                    rule.advice
                    for rule in rules
                    if rule.name.startswith("generic-") and rule.regex.search(line)
                ]
            if advice:
                found.append(Finding(name, number, line.strip(), " ".join(advice)))
    return found


def span(text: str) -> str:
    """A Markdown code span that survives backticks and pipes in the text."""
    text = text.replace("|", "\\|")
    longest = max((len(run) for run in re.findall(r"`+", text)), default=0)
    fence = "`" * (longest + 1)
    pad = " " if text.startswith("`") or text.endswith("`") else ""
    return f"{fence}{pad}{text}{pad}{fence}"


def excerpt(text: str) -> str:
    return text if len(text) <= EXCERPT else text[: EXCERPT - 3].rstrip() + "..."


def render(found: list[Finding], index: Repo) -> str:
    """The text of `docs.md`."""
    by_file: dict[str, list[Finding]] = defaultdict(list)
    for item in found:
        by_file[item.file].append(item)
    brief = [name for name in by_file if is_brief(name)]
    other = [name for name in by_file if not is_brief(name)]
    count = Counter(item.file for item in found)
    clean = [
        name for name in documents(index) if is_brief(name) and name not in by_file
    ]
    lines = [
        "# User-facing statements that the cutover makes false",
        "",
        f"{sum(count[n] for n in brief)} statements in {len(brief)} documents of the brief. "
        f"{sum(count[n] for n in other)} more in {len(other)} documents outside it "
        "(the contributor files of `.github/`, `scripts/README.md` and `tools/ui-dev/README.md`).",
        "",
        "`CHANGELOG.md` is left out on purpose. Its old entries name Python files and stay as "
        "they are. The scan also skips `docs/api/` and `docs/api.zh-CN/`, which `files.tsv` "
        "removes with the Python docstrings they come from, and `docs/rust-rewrite/`, which "
        "holds the documents of the port.",
        "",
        "These documents of the brief have no false statement: "
        + ", ".join(f"`{name}`" for name in clean)
        + ".",
        "",
        "A statement is one line. A line is listed when it names a file that `files.tsv` removes, "
        "a test that `tests.tsv` drops, or a thing that a rule of `docs-rules.tsv` covers. "
        "The last column says what to write instead. `tools/cutover/run.py docs` rebuilds this "
        "file, so rerun it after a document or a table changes.",
        "",
        "## Count by document",
        "",
        "| Document | Statements |",
        "| --- | ---: |",
    ]
    for name in brief + other:
        lines.append(f"| `{name}` | {count[name]} |")
    for title, names in (("Documents of the brief", brief), ("Other documents", other)):
        lines += ["", f"## {title}"]
        for name in names:
            lines += [
                "",
                f"### `{name}`",
                "",
                f"{count[name]} statements.",
                "",
                "| Line | Text | Write instead |",
                "| ---: | --- | --- |",
            ]
            for item in by_file[name]:
                advice = item.advice.replace("|", "\\|")
                lines.append(f"| {item.line} | {span(excerpt(item.text))} | {advice} |")
    return "\n".join(lines) + "\n"
