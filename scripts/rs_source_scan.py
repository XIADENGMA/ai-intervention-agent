"""Lexer-level scan of Rust source for string literals, comments and test code.

The i18n gates for the Rust page (``check_i18n_rs_no_cjk.py``, ``check_i18n_orphan_keys.py``,
``check_i18n_param_signatures.py``) need to know which text is a string literal, which is a
comment and which belongs to a test. Regexes cannot tell: ``//`` inside a string looks like a
comment, a quote inside a raw string or a char literal looks like the start of a string, a
lifetime looks like an unclosed char, and every wrong guess shifts the pairing of all the quotes
that follow. This module walks the source once, the way a tokenizer does:

- ``"..."`` strings with their escapes decoded (``\\u{4e2d}`` is Chinese text that no reader and
  no regex over the source sees), and the ``b``, ``c`` prefixes;
- raw strings ``r"..."``, ``r#"..."#`` with any number of hashes (``br`` and ``cr`` too);
- char and byte literals, told apart from lifetimes and loop labels;
- ``//`` comments (doc comments too) and ``/* */`` comments, which nest in Rust;
- test code: an item behind ``#[cfg(test)]`` or ``#[test]`` (and the like), and a whole file behind
  ``#![cfg(test)]``.

The scanner does not parse Rust. Test code ends where the braces of the item end, found over the
token stream, so a brace inside a string or a comment does not count.
"""

from __future__ import annotations

import re
from bisect import bisect_right
from dataclasses import dataclass
from pathlib import Path

#: Attributes that mark the item behind them as test code, by the last name of their path.
TEST_ATTRIBUTE_NAMES = frozenset({"test", "wasm_bindgen_test", "rstest"})

_IDENT_START = re.compile(r"[^\W\d]", re.UNICODE)
_IDENT_BODY = re.compile(r"\w", re.UNICODE)
_STRING_PREFIXES = frozenset({"b", "c"})
_RAW_PREFIXES = frozenset({"r", "br", "cr"})

_SIMPLE_ESCAPES = {
    "n": "\n",
    "r": "\r",
    "t": "\t",
    "\\": "\\",
    "0": "\0",
    "'": "'",
    '"': '"',
}


@dataclass(frozen=True)
class Token:
    """One token: ``kind`` is ``ident``, ``number``, ``punct``, ``lifetime``, ``str``, ``char``
    or ``comment``. White space is not a token. ``text`` is the decoded value of a literal, the
    source text of everything else."""

    kind: str
    text: str
    start: int
    end: int
    line: int


@dataclass(frozen=True)
class Literal:
    """A string or char literal. ``line`` is the line of its first character.

    ``range_end`` is true for a char literal next to ``..`` or ``..=``, as in
    ``('\\u{3400}'..='\\u{9fff}').contains(&c)``: code that classifies text, not text."""

    line: int
    text: str
    kind: str
    in_test: bool
    range_end: bool = False


def _decode_escapes(body: str) -> str:
    """The text a non-raw string stands for. A malformed escape is kept as written."""
    out: list[str] = []
    i = 0
    n = len(body)
    while i < n:
        ch = body[i]
        if ch != "\\" or i + 1 >= n:
            out.append(ch)
            i += 1
            continue
        nxt = body[i + 1]
        if nxt in _SIMPLE_ESCAPES:
            out.append(_SIMPLE_ESCAPES[nxt])
            i += 2
        elif nxt == "x" and re.fullmatch(r"[0-9a-fA-F]{2}", body[i + 2 : i + 4]):
            out.append(chr(int(body[i + 2 : i + 4], 16)))
            i += 4
        elif nxt == "u" and body[i + 2 : i + 3] == "{":
            close = body.find("}", i + 3)
            digits = body[i + 3 : close].replace("_", "") if close != -1 else ""
            if close != -1 and re.fullmatch(r"[0-9a-fA-F]{1,6}", digits):
                code = int(digits, 16)
                out.append(chr(code) if code <= 0x10FFFF else body[i : close + 1])
                i = close + 1
            else:
                out.append(body[i : i + 2])
                i += 2
        elif nxt in "\r\n":
            # A backslash before a line break joins the lines and drops the indentation.
            i += 2
            while i < n and body[i] in " \t\r\n":
                i += 1
        else:
            out.append(body[i : i + 2])
            i += 2
    return "".join(out)


def tokens(src: str) -> list[Token]:
    """Every token of ``src`` except white space, in order."""
    line_starts = [0]
    for match in re.finditer(r"\n", src):
        line_starts.append(match.end())

    def line_of(offset: int) -> int:
        return bisect_right(line_starts, offset)

    out: list[Token] = []
    i = 0
    n = len(src)

    def add(kind: str, text: str, start: int, end: int) -> None:
        out.append(Token(kind, text, start, end, line_of(start)))

    while i < n:
        ch = src[i]
        if ch.isspace():
            i += 1
        elif src.startswith("//", i):
            end = src.find("\n", i)
            end = n if end == -1 else end
            add("comment", src[i:end], i, end)
            i = end
        elif src.startswith("/*", i):
            depth = 1
            j = i + 2
            while j < n and depth:
                if src.startswith("/*", j):
                    depth += 1
                    j += 2
                elif src.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            add("comment", src[i:j], i, j)
            i = j
        elif ch == '"':
            i = _read_string(src, i, i, add)
        elif ch == "'":
            i = _read_quote(src, i, i, add)
        elif _IDENT_START.match(ch) or ch == "_":
            j = i + 1
            while j < n and (_IDENT_BODY.match(src[j]) or src[j] == "_"):
                j += 1
            word = src[i:j]
            if j < n and src[j] == '"' and word in _STRING_PREFIXES:
                i = _read_string(src, j, i, add)
            elif (
                word in _RAW_PREFIXES
                and j < n
                and src[j] in '"#'
                and _raw_opens(src, j)
            ):
                i = _read_raw(src, j, i, add)
            elif j < n and src[j] == "'" and word == "b":
                i = _read_quote(src, j, i, add)
            else:
                add("ident", word, i, j)
                i = j
        elif ch.isdigit():
            j = i + 1
            while j < n and (src[j].isalnum() or src[j] in "_."):
                # ``1..2`` is a range, and ``1.max(2)`` a method call on a number.
                if src[j] == "." and (
                    src.startswith("..", j)
                    or _IDENT_START.match(src[j + 1 : j + 2] or " ")
                ):
                    break
                j += 1
            add("number", src[i:j], i, j)
            i = j
        else:
            add("punct", ch, i, i + 1)
            i += 1
    return out


def _raw_opens(src: str, at: int) -> bool:
    """True when ``src[at:]`` is ``#``\\* followed by a quote: the opening of a raw string."""
    j = at
    while j < len(src) and src[j] == "#":
        j += 1
    return j < len(src) and src[j] == '"'


def _read_string(src: str, quote: int, start: int, add) -> int:
    j = quote + 1
    n = len(src)
    while j < n and src[j] != '"':
        j += 2 if src[j] == "\\" else 1
    end = min(j + 1, n)
    add("str", _decode_escapes(src[quote + 1 : min(j, n)]), start, end)
    return end


def _read_raw(src: str, at: int, start: int, add) -> int:
    hashes = 0
    j = at
    while src[j] == "#":
        hashes += 1
        j += 1
    body_start = j + 1
    closing = '"' + "#" * hashes
    close = src.find(closing, body_start)
    if close == -1:
        add("str", src[body_start:], start, len(src))
        return len(src)
    add("str", src[body_start:close], start, close + len(closing))
    return close + len(closing)


def _read_quote(src: str, quote: int, start: int, add) -> int:
    """A char (or byte) literal, or a lifetime or a loop label."""
    n = len(src)
    nxt = src[quote + 1 : quote + 2]
    if nxt == "\\":
        j = quote + 1
        while j < n and src[j] != "'":
            j += 2 if src[j] == "\\" else 1
        end = min(j + 1, n)
        add("char", _decode_escapes(src[quote + 1 : min(j, n)]), start, end)
        return end
    if nxt and src[quote + 2 : quote + 3] == "'":
        add("char", nxt, start, quote + 3)
        return quote + 3
    j = quote + 1
    while j < n and (_IDENT_BODY.match(src[j]) or src[j] == "_"):
        j += 1
    if j == quote + 1:
        add("punct", "'", start, quote + 1)
        return quote + 1
    add("lifetime", src[quote:j], start, j)
    return j


def _skip_attribute(toks: list[Token], at: int) -> int:
    """The index after the attribute that starts at ``toks[at]`` (``#``), or ``at`` when it is not one."""
    i = at + 1
    if i < len(toks) and toks[i].text == "!":
        i += 1
    if i >= len(toks) or toks[i].text != "[":
        return at
    depth = 0
    while i < len(toks):
        if toks[i].kind == "punct":
            if toks[i].text == "[":
                depth += 1
            elif toks[i].text == "]":
                depth -= 1
                if depth == 0:
                    return i + 1
        i += 1
    return len(toks)


def _is_test_attribute(body: list[Token]) -> bool:
    """Whether the tokens inside ``#[...]`` mark test code."""
    words = [t.text for t in body if t.kind == "ident"]
    if not words:
        return False
    if words[0] == "cfg":
        return "test" in words and "not" not in words
    return words[-1] in TEST_ATTRIBUTE_NAMES and words[0] != "cfg_attr"


def _item_end(toks: list[Token], at: int) -> int:
    """The index after the item that starts at ``toks[at]``: the first ``;`` outside any bracket,
    or the ``}`` that closes the first ``{`` outside any other bracket."""
    depth = 0
    i = at
    while i < len(toks):
        tok = toks[i]
        if tok.kind == "punct":
            if tok.text in "([{":
                depth += 1
            elif tok.text in ")]":
                depth -= 1
            elif tok.text == "}":
                depth -= 1
                if depth <= 0:
                    return i + 1
            elif tok.text == ";" and depth == 0:
                return i + 1
        i += 1
    return len(toks)


def _test_items(toks: list[Token]) -> list[tuple[int, int, int]]:
    """``(attribute index, first index of the item, index after the item)`` for each test item.

    A file that starts with ``#![cfg(test)]`` is one item that covers every token."""
    items: list[tuple[int, int, int]] = []
    i = 0
    while i < len(toks):
        if toks[i].kind == "punct" and toks[i].text == "#":
            after = _skip_attribute(toks, i)
            if after == i:
                i += 1
                continue
            inner = toks[i + 1].text == "!"
            body = toks[i + (3 if inner else 2) : after - 1]
            if _is_test_attribute(body):
                if inner:
                    return [(i, i, len(toks))]
                first = after
                while first < len(toks) and toks[first].text == "#":
                    skipped = _skip_attribute(toks, first)
                    if skipped == first:
                        break
                    first = skipped
                if first < len(toks):
                    stop = _item_end(toks, first)
                    items.append((i, first, stop))
                    i = stop
                    continue
            i = after
        else:
            i += 1
    return items


def test_spans(toks: list[Token]) -> list[tuple[int, int]]:
    """Character spans ``(start, end)`` of the test code in a token list."""
    return [
        (toks[attribute].start, toks[max(first, stop - 1)].end)
        for attribute, first, stop in _test_items(toks)
    ]


def declared_test_modules(src: str) -> list[str]:
    """Names of the modules that ``src`` declares as ``#[cfg(test)] mod name;``.

    Their code is in other files: ``name.rs``, or ``name/mod.rs``, next to the file of ``src``."""
    toks = tokens(src)
    names: list[str] = []
    for _, first, stop in _test_items(toks):
        words = [t for t in toks[first:stop] if t.kind != "comment"]
        # ``pub(crate) mod name;`` and ``mod name;``: the item ends in ``;``, not in a block.
        if words and words[-1].text == ";":
            for index, word in enumerate(words[:-1]):
                if (
                    word.text == "mod"
                    and index + 1 < len(words)
                    and words[index + 1].kind == "ident"
                ):
                    names.append(words[index + 1].text)
                    break
    return names


def test_flags(toks: list[Token]) -> list[bool]:
    """For each token, whether it sits in test code."""
    spans = test_spans(toks)
    flags: list[bool] = []
    cursor = 0
    for tok in toks:
        while cursor < len(spans) and spans[cursor][1] <= tok.start:
            cursor += 1
        flags.append(
            cursor < len(spans) and spans[cursor][0] <= tok.start < spans[cursor][1]
        )
    return flags


def string_literals(src: str) -> list[Literal]:
    """Every string and char literal of ``src``, with the flag whether it sits in test code."""
    toks = tokens(src)
    flags = test_flags(toks)
    code = [index for index, tok in enumerate(toks) if tok.kind != "comment"]
    position = {index: place for place, index in enumerate(code)}

    def dots(place: int) -> bool:
        """Whether the two code tokens that start at ``place`` are ``..``."""
        pair = [toks[code[k]].text for k in range(place, min(place + 2, len(code)))]
        return pair == [".", "."]

    found: list[Literal] = []
    for index, (tok, flag) in enumerate(zip(toks, flags, strict=True)):
        if tok.kind not in {"str", "char"}:
            continue
        range_end = False
        if tok.kind == "char":
            place = position[index]
            before = place >= 2 and dots(place - 2)
            before_eq = (
                place >= 3 and dots(place - 3) and toks[code[place - 1]].text == "="
            )
            range_end = before or before_eq or dots(place + 1)
        found.append(Literal(tok.line, tok.text, tok.kind, flag, range_end))
    return found


#: Files with these names hold the submodules of their own directory.
_MODULE_ROOT_NAMES = frozenset({"mod.rs", "lib.rs", "main.rs"})


def _module_dir(path: Path) -> Path:
    """Where the submodules of the module whose code is in ``path`` live."""
    if path.name in _MODULE_ROOT_NAMES:
        return path.parent
    return path.with_suffix("")


def test_files(files: list[Path], root: Path) -> set[Path]:
    """The files of ``files`` that hold test code as a whole.

    That is a file that a ``#[cfg(test)] mod name;`` declares (``name.rs`` or ``name/mod.rs``)
    with everything under the directory ``name/``, a file named ``tests.rs``, and a file under a
    directory named ``tests``. Test code inside a file, behind ``#[cfg(test)]``, is not found
    here: :func:`string_literals` flags it."""
    marked_files: set[Path] = set()
    marked_dirs: set[Path] = set()
    for path in files:
        src = path.read_text(encoding="utf-8", errors="ignore")
        for name in declared_test_modules(src):
            module = _module_dir(path) / name
            marked_files.update({module.with_suffix(".rs"), module / "mod.rs"})
            marked_dirs.add(module)
    found: set[Path] = set()
    for path in files:
        try:
            parts = path.relative_to(root).parts
        except ValueError:
            parts = path.parts
        if (
            path in marked_files
            or any(parent in marked_dirs for parent in path.parents)
            or "tests" in parts[:-1]
            or path.name == "tests.rs"
        ):
            found.add(path)
    return found


def rust_sources(root: Path, patterns: tuple[str, ...]) -> list[Path]:
    """The ``.rs`` files under the directories of ``root`` that match ``patterns``.

    Files that hold test code as a whole (see :func:`test_files`) are left out."""
    directories = [
        path
        for pattern in patterns
        for path in sorted(root.glob(pattern))
        if path.is_dir()
    ]
    files = sorted(
        {path for directory in directories for path in directory.rglob("*.rs")}
    )
    skipped = test_files(files, root)
    return [path for path in files if path not in skipped]
