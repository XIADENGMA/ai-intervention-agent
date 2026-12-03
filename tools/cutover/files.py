"""Check `files.tsv` against the tracked files of the repository.

A row of `files.tsv` is a glob pattern and a decision. The first row whose pattern matches a
path decides that path, so write the specific rows before the general ones.

- `**/` matches zero or more directories. Any other `**` matches any run of characters,
  slashes included.
- `*` matches any run of characters except `/`.
- `?` matches one character except `/`.
- `{a,b}` offers alternatives.

The tests under `tests/` are not listed here. `tests.tsv` has one row for each of them.
"""

from __future__ import annotations

import re
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path

from tsv import read_table

ACTIONS = ("remove", "keep", "rewrite", "generate", "defer")
HEADER = ("pattern", "class", "action", "reason", "replacement")


@dataclass
class Rule:
    """One row of the table, with the paths it decides."""

    line: int
    pattern: str
    cls: str
    action: str
    reason: str
    replacement: str
    regexes: list[re.Pattern[str]] = field(default_factory=list)
    claimed: list[str] = field(default_factory=list)
    matched: int = 0

    def matches(self, path: str) -> bool:
        return any(regex.fullmatch(path) for regex in self.regexes)


def expand(pattern: str) -> list[str]:
    """Expand the `{a,b}` groups of a pattern into plain patterns."""
    start = pattern.find("{")
    if start < 0:
        return [pattern]
    end = pattern.find("}", start)
    if end < 0:
        raise ValueError(f"unclosed brace in {pattern!r}")
    head, tail = pattern[:start], pattern[end + 1 :]
    out: list[str] = []
    for choice in pattern[start + 1 : end].split(","):
        out.extend(expand(head + choice + tail))
    return out


def to_regex(pattern: str) -> re.Pattern[str]:
    """Turn a glob into a regular expression that must match the whole path."""
    parts: list[str] = []
    index = 0
    while index < len(pattern):
        char = pattern[index]
        if pattern.startswith("**/", index):
            parts.append("(?:.*/)?")
            index += 3
            continue
        if pattern.startswith("**", index):
            parts.append(".*")
            index += 2
            continue
        if char == "*":
            parts.append("[^/]*")
        elif char == "?":
            parts.append("[^/]")
        else:
            parts.append(re.escape(char))
        index += 1
    return re.compile("".join(parts))


def load(path: Path) -> list[Rule]:
    """Read the table. A bad pattern raises ValueError."""
    rules: list[Rule] = []
    for number, row in enumerate(read_table(path), start=2):
        rule = Rule(
            line=number,
            pattern=row["pattern"],
            cls=row["class"],
            action=row["action"],
            reason=row["reason"],
            replacement=row["replacement"],
        )
        rule.regexes = [to_regex(item) for item in expand(rule.pattern)]
        rules.append(rule)
    return rules


@dataclass
class Report:
    """What the check found."""

    unmatched: list[str]
    dead: list[Rule]
    shadowed: list[Rule]
    bad_rows: list[str]
    by_action: Counter[str]
    by_class: Counter[str]
    total: int

    @property
    def clean(self) -> bool:
        return not (self.unmatched or self.dead or self.shadowed or self.bad_rows)


def check(rules: list[Rule], paths: list[str]) -> Report:
    """Give every path to the first rule that matches it, then look for loose ends."""
    unmatched: list[str] = []
    by_action: Counter[str] = Counter()
    by_class: Counter[str] = Counter()
    for rule in rules:
        rule.claimed = []
        rule.matched = 0
    for path in paths:
        owner = None
        for rule in rules:
            if rule.matches(path):
                rule.matched += 1
                if owner is None:
                    owner = rule
                    rule.claimed.append(path)
        if owner is None:
            unmatched.append(path)
            continue
        by_action[owner.action] += 1
        by_class[owner.cls] += 1
    bad = []
    for rule in rules:
        if rule.action not in ACTIONS:
            bad.append(
                f"line {rule.line}: action {rule.action!r} is not one of {ACTIONS}"
            )
        for key in ("pattern", "class", "reason", "replacement"):
            if not getattr(rule, key if key != "class" else "cls"):
                bad.append(f"line {rule.line}: {key} is empty")
    dead = [rule for rule in rules if rule.matched == 0]
    shadowed = [rule for rule in rules if rule.matched and not rule.claimed]
    return Report(unmatched, dead, shadowed, bad, by_action, by_class, len(paths))


def tracked(files: tuple[str, ...]) -> list[str]:
    """The paths that `files.tsv` has to decide: every tracked path outside `tests/`."""
    return [name for name in files if not name.startswith("tests/")]


def render(report: Report, rules: list[Rule] | None = None) -> str:
    """The text that `files-check` prints. Pass the rules to list the paths each one decides."""
    lines = [f"{report.total} paths outside tests/"]
    for action in ACTIONS:
        lines.append(f"  {action}: {report.by_action[action]}")
    for rule in rules or []:
        lines.append(f"{len(rule.claimed):5d}  {rule.action:8s}  {rule.pattern}")
    for name in report.unmatched:
        lines.append(f"unmatched: {name}")
    for rule in report.dead:
        lines.append(f"dead pattern (line {rule.line}): {rule.pattern}")
    for rule in report.shadowed:
        lines.append(
            f"shadowed pattern (line {rule.line}, an earlier row decides every path): "
            f"{rule.pattern}"
        )
    lines.extend(report.bad_rows)
    return "\n".join(lines)
