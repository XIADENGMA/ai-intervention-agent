#!/usr/bin/env python3
"""Carry a change of the default `[feedback]` texts into the recorded contract data.

The recorded answers of the oracle hold the default `resubmit_prompt` and `prompt_suffix` of the
template `config.toml.default`, in the answer of a route, in the text of a tool result, in a
printed configuration and in a copy of the template. When the template gets other defaults on
purpose, the Rust server differs from those records by design. The data is then rewritten, so
that the replay checks everything else again. Run it from the root of a checkout:

    python3 tools/golden/retext_defaults.py --old-rev HEAD            # rewrite the files
    python3 tools/golden/retext_defaults.py --old-rev HEAD --check    # fail when a rewrite is due

`--old-rev` names the revision whose `config.toml.default` holds the texts to replace. The new
texts are the ones of the template in the working tree. The first run of this tool moved the
defaults of the oracle (`请立即调用 interactive_feedback 工具` and
`\\n请积极调用 interactive_feedback 工具`) to the texts that the server has since 2.0.1.

What the tool rewrites, in this order:

1. Each changed block of lines of the template (a comment above a key, the key line). A recorded
   copy of the template gets the new comments and the new value together.
2. Each default text by itself. It stays a text of the same kind: a recorded line of TOML or a
   printed JSON object holds the new text with its newlines written as `\\n`, a plain answer holds
   real newlines. The kind shows in the file as the number of backslashes that a newline has.

3. The digest of a verbatim copy of the template. A golden file of the MCP scenarios does not keep
   the text of a file that it lists, it keeps `<string of N characters, sha256 H>` and the size
   in bytes. A copy that the server wrote from the template gets the numbers of the new template.
   A copy that the migration of a legacy file edited after the copy has other numbers, and this
   tool cannot make them: take them from `cargo xtask contract mcp-verify`, after you check that
   the file grew by as much as the plain copy did (`mcp_cli_print_config_legacy_jsonc`).

4. The summary of a default text in a vector of limits: its length in characters and its first
   and last two characters (`mcp_settings`, field `limits`). The tool computes them from the text.

The edit works on the text of the file, so the format of the file does not change. It stops when
an old text is left in a form that it does not know. A vector file is written the way the
recorders write it (`tools/golden/vectors/_util.py`, no time and no name in the gzip header).

Only data that reads the default of the server is rewritten (see `DEPENDENT_VECTORS`). A vector
that passes the old texts as plain input and output stays as it is: the code under test does not
look at them.

Python 3.11 or later. It reads and writes JSON and gzip files only.
"""

from __future__ import annotations

import argparse
import difflib
import gzip
import hashlib
import itertools
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TEMPLATE = "config.toml.default"

# The glob of each directory whose files are rewritten as they are.
FILE_GLOBS = (
    "contract/golden/*.json",
    "contract/mcp/golden/*.json",
    "contract/mcp/*.json",
    "contract/scenarios/*.json",
)

# The vectors whose replay reads the defaults of this program (the answer of a route, the dump of
# a section). The other vectors hold the old texts as plain data, and the replay passes them
# through. `config_manager` is not here on purpose: it keeps hashes of the files and of the
# configuration, which no edit of the text can follow. Its replay reads the texts of this
# program as the texts of the oracle before it hashes them (`oracle_view` in
# `crates/ai-intervention-agent/tests/vectors_config_manager.rs`).
DEPENDENT_VECTORS = (
    "config_sections",
    "gap_page_c_prompts",
    "mcp_settings",
    "notify_settings_feedback",
)

KEYS = ("resubmit_prompt", "prompt_suffix")
# A newline of a text that sits at depth N of JSON strings has N-1 backslashes in front of `n`, and
# a quote has 2^N - 1. Four levels cover a text in a TOML line in a printed JSON object in a log
# line in a tool result.
MAX_DEPTH = 4


def escape(text: str, depth: int, ascii_levels: tuple[bool, ...] = ()) -> str:
    """The text as it is written in a JSON string that sits `depth` levels deep.

    `ascii_levels` names the levels (the first one is the innermost) whose writer put every
    non-ASCII character as `\\uXXXX`. The body of a route is such a text: Flask writes it that way,
    and the vector file holds it as one string.
    """
    for level in range(depth):
        ascii_ = level < len(ascii_levels) and ascii_levels[level]
        text = json.dumps(text, ensure_ascii=ascii_)[1:-1]
    return text


def forms(depth: int) -> list[tuple[bool, ...]]:
    """Each way that a text at `depth` is written: its inner levels are ASCII or not, and the
    file itself (the outermost level) is not."""
    return [
        (*inner, False) for inner in itertools.product((False, True), repeat=depth - 1)
    ]


def template_at(rev: str | None) -> str:
    """The text of the template at `rev`, or of the working tree when `rev` is None."""
    if rev is None:
        return (ROOT / TEMPLATE).read_text(encoding="utf-8")
    shown = subprocess.run(
        ["git", "show", f"{rev}:{TEMPLATE}"],
        cwd=ROOT,
        check=True,
        capture_output=True,
    )
    return shown.stdout.decode("utf-8")


def defaults_of(template: str) -> dict[str, str]:
    feedback = tomllib.loads(template)["feedback"]
    return {key: feedback[key] for key in KEYS}


def changed_blocks(old: str, new: str) -> list[tuple[str, str]]:
    """Each run of lines that the template changed, as old text and new text.

    A run that ends in the line of a key is split in two: the comments above the key, and the key
    line. The manager edits a key line and leaves the comments, so a copy of the template that
    holds an edited key still needs the new comments.
    """
    old_lines = old.splitlines(keepends=True)
    new_lines = new.splitlines(keepends=True)
    matcher = difflib.SequenceMatcher(None, old_lines, new_lines, autojunk=False)
    blocks = []
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag == "equal":
            continue
        before = old_lines[i1:i2]
        after = new_lines[j1:j2]
        if not before:
            raise SystemExit(
                "the template got lines with no old line to anchor them: "
                f"{''.join(after)[:80]!r}. Change a neighbouring line, or edit by hand."
            )
        old_head, old_tail = split_key_line(before)
        new_head, new_tail = split_key_line(after)
        if old_head and old_tail and new_head and new_tail:
            blocks.append(("".join(old_head), "".join(new_head)))
            blocks.append(("".join(old_tail), "".join(new_tail)))
        else:
            blocks.append(("".join(before), "".join(after)))
    return blocks


def split_key_line(lines: list[str]) -> tuple[list[str], list[str]]:
    """The comment lines at the start of a run, and the lines after them."""
    cut = 0
    while cut < len(lines) and lines[cut].startswith("#"):
        cut += 1
    return lines[:cut], lines[cut:]


DIGEST = re.compile(
    r'("bytes": )(\d+)(,\s*"text": "<string of )(\d+)( characters, sha256 )([0-9a-f]{64})(>")'
)


SUMMARY = re.compile(
    r'("field": "(?P<key>\w+)",\s*"unit": "(?P<unit>(?: |\\[tnr])*)",\s*"count": \d+,\s*"length": )'
    r'(?P<length>\d+)(,\s*"head": ")(?P<head>[^"]*)(",\s*"tail": ")(?P<tail>[^"]*)(")'
)


def summary(text: str) -> tuple[int, str, str]:
    """Length, first two and last two characters, as the limits of `mcp_settings` keep them."""
    return (
        len(text),
        json.dumps(text[:2], ensure_ascii=False)[1:-1],
        json.dumps(text[-2:], ensure_ascii=False)[1:-1],
    )


def fingerprint(template: str) -> tuple[int, int, str]:
    """Bytes, characters and sha256 of a text, as a golden file of the MCP scenarios keeps them."""
    raw = template.encode("utf-8")
    return len(raw), len(template), hashlib.sha256(raw).hexdigest()


class Rewrite:
    """The pairs of old and new text, and the count of what a run replaced."""

    def __init__(
        self,
        old: dict[str, str],
        new: dict[str, str],
        blocks: list[tuple[str, str]],
        templates: tuple[str, str],
    ):
        self.old = old
        self.new = new
        self.blocks = blocks
        self.old_print = fingerprint(templates[0])
        self.new_print = fingerprint(templates[1])
        self.count = 0
        for key in KEYS:
            if old[key] == new[key]:
                continue
            for other in KEYS:
                if old[key].strip() in new[other]:
                    raise SystemExit(
                        f"the new {other} holds the old {key}, so a rerun would grow it"
                    )

    def swap(self, text: str, before: str, after: str) -> str:
        """Replace every form of `before` by the same form of `after`, deepest form first.

        A newline, a quote or a backslash in `before` shows how deep a form sits. A text without
        one goes through `prompt`.
        """
        for depth in range(MAX_DEPTH, 0, -1):
            for levels in forms(depth):
                old = escape(before, depth, levels)
                if old and old in text:
                    self.count += text.count(old)
                    text = text.replace(old, escape(after, depth, levels))
        return text

    def prompt(self, text: str, before: str, after: str) -> str:
        """Replace `before` when nothing in it shows how deep it sits.

        A text that sits in a quoted literal needs its newlines escaped once more than a text
        that stands by itself, and `before` has no newline to show it. The quote in front of it
        tells: it has `2^k - 1` backslashes at depth `k`, and none where it ends the JSON string
        of the file. A text with non-ASCII characters may also have been written as `\\uXXXX` by
        one inner level, and then each `\\u` has `2^(depth - level)` backslashes in front of it.
        """
        core = json.dumps(before, ensure_ascii=True)[1:-1]
        variants = {before: 0}
        if core != before:
            for slashes in (8, 4, 2):
                variants[core.replace("\\u", "\\" * slashes + "u")] = slashes
        pattern = re.compile("|".join(re.escape(v) for v in variants))
        out = []
        last = 0
        for found in pattern.finditer(text):
            start = found.start()
            quote = re.search(r'(\\*)"$', text[max(0, start - 40) : start])
            depth = 1
            if quote and quote.group(1):
                slashes = len(quote.group(1))
                level = (slashes + 1).bit_length() - 1
                if slashes + 1 != 1 << level:
                    raise SystemExit(
                        f"a quote with {slashes} backslashes in front of {before!r}: unknown form"
                    )
                depth = level + 1
            elif start and text[start - 1] == "'":
                raise SystemExit(
                    f"{before!r} sits in single quotes, which this tool does not know"
                )
            ascii_level = ()
            if variants[found.group(0)]:
                inner = depth - variants[found.group(0)].bit_length() + 1
                if inner < 1:
                    raise SystemExit(
                        f"{found.group(0)!r} is escaped deeper than the quote around it"
                    )
                ascii_level = tuple(level == inner for level in range(1, depth + 1))
            out.append(text[last:start])
            out.append(escape(after, depth, ascii_level))
            last = found.end()
            self.count += 1
        out.append(text[last:])
        return "".join(out)

    def digests(self, text: str) -> str:
        """The digest and the size of each verbatim copy of the old template."""

        def fix(found: re.Match[str]) -> str:
            seen = (int(found[2]), int(found[4]), found[6])
            if seen != self.old_print:
                return found[0]
            self.count += 1
            size, chars, sha = self.new_print
            return f"{found[1]}{size}{found[3]}{chars}{found[5]}{sha}{found[7]}"

        return DIGEST.sub(fix, text)

    def summaries(self, text: str) -> str:
        """The summary of a default that a blank text gave back."""

        def fix(found: re.Match[str]) -> str:
            key = found["key"]
            if key not in self.old or self.old[key] == self.new[key]:
                return found[0]
            if (int(found["length"]), found["head"], found["tail"]) != summary(
                self.old[key]
            ):
                return found[0]
            self.count += 1
            length, head, tail = summary(self.new[key])
            return f"{found[1]}{length}{found[5]}{head}{found[7]}{tail}{found[9]}"

        return SUMMARY.sub(fix, text)

    def text(self, text: str) -> str:
        text = self.digests(text)
        text = self.summaries(text)
        for before, after in self.blocks:
            text = self.swap(text, before, after)
        for key in KEYS:
            before, after = self.old[key], self.new[key]
            if before == after:
                continue
            if escape(before, 2) == before:
                text = self.prompt(text, before, after)
            else:
                text = self.swap(text, before, after)
        return text

    def left_over(self, text: str) -> list[str]:
        """The old texts that a rewrite missed. A newline is a backslash in the file, so the
        words around it are what is looked for, in each form that they are written in."""
        left = []
        for key in KEYS:
            if self.old[key] == self.new[key]:
                continue
            words = self.old[key].strip()
            for depth in range(1, MAX_DEPTH + 1):
                if any(escape(words, depth, levels) in text for levels in forms(depth)):
                    left.append(words)
                    break
        return left


def read(path: Path) -> str:
    raw = path.read_bytes()
    if path.suffix == ".gz":
        raw = gzip.decompress(raw)
    return raw.decode("utf-8")


def write(path: Path, text: str) -> None:
    raw = text.encode("utf-8")
    if path.suffix == ".gz":
        with open(path, "wb") as raw_file:
            with gzip.GzipFile(
                filename="", mode="wb", fileobj=raw_file, mtime=0
            ) as packed:
                packed.write(raw)
    else:
        path.write_bytes(raw)


def targets() -> list[Path]:
    found: list[Path] = []
    for pattern in FILE_GLOBS:
        found.extend(sorted(ROOT.glob(pattern)))
    for name in DEPENDENT_VECTORS:
        for suffix in (".json.gz", ".json"):
            path = ROOT / "contract" / "vectors" / f"{name}{suffix}"
            if path.exists():
                found.append(path)
                break
        else:
            raise SystemExit(f"no vector file for {name}")
    return found


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument(
        "--old-rev", required=True, help="revision with the texts to replace"
    )
    parser.add_argument(
        "--check", action="store_true", help="fail when a rewrite is due"
    )
    parser.add_argument(
        "--files", nargs="*", type=Path, help="rewrite only these files"
    )
    args = parser.parse_args(argv)

    old_template = template_at(args.old_rev)
    new_template = template_at(None)
    old = defaults_of(old_template)
    new = defaults_of(new_template)
    if old == new:
        print("the defaults are the same at that revision: nothing to do")
        return 0
    rewrite = Rewrite(
        old,
        new,
        changed_blocks(old_template, new_template),
        (old_template, new_template),
    )

    due = 0
    for path in args.files or targets():
        path = path if path.is_absolute() else ROOT / path
        before = read(path)
        rewrite.count = 0
        after = rewrite.text(before)
        left = rewrite.left_over(after)
        if left:
            raise SystemExit(
                f"{path.relative_to(ROOT)} still holds {left!r} in a form that is not known"
            )
        if after == before:
            continue
        json.loads(after)
        due += 1
        print(
            f"{'to do' if args.check else 'edit '} {path.relative_to(ROOT)}  ({rewrite.count} texts)"
        )
        if not args.check:
            write(path, after)
    if args.check and due:
        print(f"{due} files are due", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
