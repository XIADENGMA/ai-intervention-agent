#!/usr/bin/env python3
"""对照静态调用传入的参数，和 locale 值里的占位符。

运行时少传参数，界面会直接显示 ``{{name}}``，拼写错误不容易发现。本脚本把调用处传入的
参数名，和 ``en.json`` 里同一个 key 的 ``{{name}}`` / ICU 占位符对比，报告缺少的参数
（missing）、多余的参数（extra）和不存在的 key（unknown key）。

三类源码会被扫描：

- Web UI：``static/js/*.js`` 里的 ``t('key', { … })``（留下来的共享脚本），以及
  ``crates/aiia-ui*/src`` 和 ``crates/ai-intervention-agent/src`` 里的非测试 Rust 代码；
- VS Code 扩展：``packages/vscode/`` 下的 ``.js`` 和 ``.ts`` 文件。

Rust 调用的识别方式
-------------------
词法扫描由 ``scripts/rs_source_scan.py`` 完成（字符串、注释、测试代码都不靠正则猜）。一个调用要
同时满足两条才会被检查：第一个实参是字符串字面量 key；被调用的名字在 ``_RS_CALLEES`` 或
``_RS_PATH_CALLEES`` 里（``t``、``translate``、``text_or``、``say``、``status``、``tl``、
``Issue::bare``、``Issue::with``）。带 ``key:`` 字段、同时带 ``params`` 字段的结构体字面量也算一次调用。

参数槽里的内容能静态确定，才报告：

- 内联：``&[("name", 值), …]``、``Params::from([("name".to_owned(), 值), …])``、
  ``args_of(&[…])``；
- 变量：``let mut args = Args::new();`` 加上同一个函数里按顺序出现的
  ``args.insert("name".to_owned(), …)``，也可以是初始化时就带一个元组数组的 ``let``；
- ``None``、``&[]``、``Params::new()`` 表示没有参数。

下面这些一律跳过，不报告：动态 key（常量、变量）、参数槽缺省的调用（``say("key")`` 没有
地方传参数）、变量被传给别的函数或被 ``extend``、``remove`` 过、``insert`` 的名字不是字面量，
以及函数形参。JS 一侧同样跳过展开语法和动态属性名。

``KNOWN_EXTRA_PARAMS`` 记录现在已有、已知的多余参数。表里的条目不报告。

默认只警告（退出码 0）；加 ``--strict`` 后，有不一致就以退出码 1 结束。

退出码：``0`` 没有问题，或默认的只警告模式；``1`` ``--strict`` 下有问题，或扫描出错；
``2`` 找不到源 locale 文件。
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))

from rs_source_scan import Token, rust_sources, test_flags, tokens

ROOT = Path(__file__).resolve().parent.parent

WEB_LOCALES_DIR = ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
VSCODE_LOCALES_DIR = ROOT / "packages" / "vscode" / "locales"
WEB_JS_DIR = ROOT / "src" / "ai_intervention_agent" / "static" / "js"
VSCODE_PKG_DIR = ROOT / "packages" / "vscode"
TEMPLATES_DIR = ROOT / "src" / "ai_intervention_agent" / "templates"

#: The Rust sources whose i18n calls are checked, as globs under the repository root.
RUST_SRC_GLOBS = ("crates/aiia-ui*/src", "crates/ai-intervention-agent/src")

#: Callees of a Rust i18n call. The key is the first argument. The value is the index of the
#: argument that holds the parameters, or ``None`` for a callee that takes none. Add a name here
#: when a new wrapper joins the page code.
_RS_CALLEES: dict[str, int | None] = {
    "t": 1,
    "translate": 1,
    "text_or": 1,
    "say": 1,
    "status": 2,
    "tl": None,
}

#: ``Type::function`` callees, with the same meaning of the value.
_RS_PATH_CALLEES: dict[tuple[str, str], int | None] = {
    ("Issue", "bare"): None,
    ("Issue", "with"): 1,
}

#: Fields that hold a key in a struct literal. The literal is a call when it has ``params`` too.
_RS_KEY_FIELDS = frozenset({"key", "i18n_key"})

#: A literal that can be a key: dotted, lower case first. Other literals are not reported as
#: unknown keys, because a callee such as ``status`` also takes plain messages.
_KEY_SHAPE_RE = re.compile(r"[a-z][A-Za-z0-9]*(?:\.[A-Za-z0-9_]+)+\Z")

#: Extra parameters that exist today and are known: ``{(key, param): why}``. Drop an entry when
#: the locale or the call changes so that it is no longer needed.
KNOWN_EXTRA_PARAMS: dict[tuple[str, str], str] = {
    ("notify.newTask", "id"): (
        "the locale text says {id}, which the runtime does not fill (it fills {{id}}); "
        "the page passes id as the old code does"
    ),
}


VENDOR_JS = {
    "mathjax-loader.js",
    "tex-mml-chtml.js",
    "lottie.min.js",
}


_T_CALL_RE = re.compile(
    r"""
    (?<![.\w])
    (?:_?tl?|hostT|__vuT|__domSecT|__ncT|tOrFallback)
    \(
      \s*
      (['"])([a-zA-Z][a-zA-Z0-9_.]+)\1        # literal key
      \s*
      (?:,\s*(\{(?:[^{}]|\{[^{}]*\})*\}))?    # optional object literal arg
      \s*\)
    """,
    re.VERBOSE,
)


_SHORTHAND_KEY_RE = re.compile(r"^['\"]?([A-Za-z_][A-Za-z0-9_]*)['\"]?$")


def _extract_param_names(obj_body: str) -> set[str]:
    """Parse the object literal body between ``{`` and ``}`` and
    return the set of top-level key names."""
    inner = obj_body.strip().removeprefix("{").removesuffix("}").strip()
    if not inner:
        return set()
    if "..." in inner:
        return {"__aiia_param_spread__"}

    out: set[str] = set()
    depth = 0
    paren_depth = 0
    buf: list[str] = []

    parts: list[str] = []
    for ch in inner:
        if ch in "{[":
            depth += 1
        elif ch in "}]":
            depth -= 1
        elif ch == "(":
            paren_depth += 1
        elif ch == ")":
            paren_depth -= 1
        if ch == "," and depth == 0 and paren_depth == 0:
            parts.append("".join(buf))
            buf = []
        else:
            buf.append(ch)
    if buf:
        parts.append("".join(buf))

    for part in parts:
        part = part.strip()
        if not part:
            continue

        colon_idx = -1
        d = 0
        pd = 0
        for i, ch in enumerate(part):
            if ch in "{[":
                d += 1
            elif ch in "}]":
                d -= 1
            elif ch == "(":
                pd += 1
            elif ch == ")":
                pd -= 1
            elif ch == ":" and d == 0 and pd == 0:
                colon_idx = i
                break
        key_expr = part[:colon_idx] if colon_idx >= 0 else part
        m = _SHORTHAND_KEY_RE.match(key_expr.strip())
        if m:
            out.add(m.group(1))
        else:
            return {"__aiia_param_dynamic__"}
    return out


_MUSTACHE_RE = re.compile(r"\{\{\s*([A-Za-z_][A-Za-z0-9_]*)\s*\}\}")

_ICU_HEAD_RE = re.compile(
    r"(?<!\{)\{\s*([A-Za-z_][A-Za-z0-9_]*)\s*,\s*"
    r"(?:plural|select|selectordinal|number|date|time|ordinal)\b",
)


def _placeholders_in(text: str) -> set[str]:
    return set(_MUSTACHE_RE.findall(text)) | set(_ICU_HEAD_RE.findall(text))


def _load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def _flatten(data: Any, prefix: str = "") -> dict[str, str]:
    """Flatten nested dicts into dotted keys → leaf string."""
    out: dict[str, str] = {}
    if isinstance(data, dict):
        for k, v in data.items():
            p = f"{prefix}.{k}" if prefix else k
            if isinstance(v, dict):
                out.update(_flatten(v, p))
            elif isinstance(v, str):
                out[p] = v
    return out


_BLOCK_COMMENT_RE = re.compile(r"/\*.*?\*/", re.DOTALL)


def _strip_source_comments(text: str) -> str:
    """Zero out ``//`` line comments and ``/* ... */`` block comments
    while preserving line offsets, so regex line-number math stays
    accurate and we don't false-positive on example snippets inside
    docstrings / contributor comments."""

    def _blank_block(m: re.Match[str]) -> str:
        s = m.group(0)
        return "".join("\n" if ch == "\n" else " " for ch in s)

    out_lines: list[str] = []
    for line in text.split("\n"):
        idx = line.find("//")
        out_lines.append(line if idx == -1 else line[:idx] + " " * (len(line) - idx))
    intermediate = "\n".join(out_lines)

    return _BLOCK_COMMENT_RE.sub(_blank_block, intermediate)


def _iter_call_sites(path: Path) -> list[tuple[int, str, str | None]]:
    """Yield ``(lineno, key, obj_body_or_None)`` for every t() call."""
    raw = path.read_text(encoding="utf-8", errors="ignore")
    text = _strip_source_comments(raw)
    results: list[tuple[int, str, str | None]] = []
    for m in _T_CALL_RE.finditer(text):
        lineno = text.count("\n", 0, m.start()) + 1
        results.append((lineno, m.group(2), m.group(3)))
    return results


def _judge(
    file: str,
    line: int,
    key: str,
    provided: set[str] | None,
    placeholders: dict[str, set[str]],
    known_keys: set[str],
) -> dict[str, Any] | None:
    """The issue for one call, or ``None`` when the call is fine or cannot be judged.

    ``provided`` is the set of parameter names the call passes, or ``None`` when that cannot
    be known from the source."""
    if key not in known_keys:
        return {
            "file": file,
            "line": line,
            "key": key,
            "kind": "unknown-key",
            "missing": [],
            "extra": [],
        }
    if provided is None:
        return None
    expected = placeholders.get(key, set())
    missing = sorted(expected - provided)
    extra = sorted(
        name for name in provided - expected if (key, name) not in KNOWN_EXTRA_PARAMS
    )
    if not missing and not extra:
        return None
    kind = (
        "missing-params"
        if missing and not extra
        else ("extra-params" if extra and not missing else "both")
    )
    return {
        "file": file,
        "line": line,
        "key": key,
        "kind": kind,
        "missing": missing,
        "extra": extra,
    }


def _collect_surface(
    label: str,
    files: list[Path],
    placeholders: dict[str, set[str]],
    locale_known_keys: set[str],
) -> list[dict[str, Any]]:
    """Return list of mismatch dicts for a surface (web or vscode)."""
    issues: list[dict[str, Any]] = []
    for path in files:
        if not path.is_file():
            continue
        if path.name in VENDOR_JS:
            continue
        rel = path.relative_to(ROOT)
        for lineno, key, obj_body in _iter_call_sites(path):
            provided: set[str] | None
            if obj_body is None:
                provided = set()
            else:
                provided = _extract_param_names(obj_body)
                if (
                    "__aiia_param_spread__" in provided
                    or "__aiia_param_dynamic__" in provided
                ):
                    provided = None
            issue = _judge(
                str(rel), lineno, key, provided, placeholders, locale_known_keys
            )
            if issue is not None:
                issues.append(issue)
    return issues


# --------------------------------------------------------------------------- Rust

_OPENERS = frozenset({"(", "[", "{"})
_CLOSERS = frozenset({")", "]", "}"})

#: Calls that turn a ``&str`` literal into a ``String`` and may stand around a parameter name.
_STR_WRAPPERS = frozenset({"to_owned", "into", "to_string"})

#: Looks a name up when the parameter slot holds a single identifier: ``None`` if unknown.
Resolver = Callable[[str], "set[str] | None"]


def _is_punct(tok: Token, text: str) -> bool:
    return tok.kind == "punct" and tok.text == text


def _is_ident(tok: Token, text: str) -> bool:
    return tok.kind == "ident" and tok.text == text


def _bracket_pairs(toks: list[Token]) -> dict[int, int]:
    """The index of each bracket token mapped to the index of its partner."""
    pairs: dict[int, int] = {}
    stack: list[int] = []
    for index, tok in enumerate(toks):
        if tok.kind != "punct":
            continue
        if tok.text in _OPENERS:
            stack.append(index)
        elif tok.text in _CLOSERS and stack:
            opener = stack.pop()
            pairs[opener] = index
            pairs[index] = opener
    return pairs


def _split_args(
    toks: list[Token], pairs: dict[int, int], open_i: int, close_i: int
) -> list[tuple[int, int]]:
    """The ranges ``(lo, hi)`` of the parts between two brackets, split at top-level commas."""
    parts: list[tuple[int, int]] = []
    start = open_i + 1
    i = start
    while i < close_i:
        tok = toks[i]
        if tok.kind == "punct" and tok.text in _OPENERS and i in pairs:
            i = pairs[i] + 1
            continue
        if _is_punct(tok, ","):
            parts.append((start, i))
            start = i + 1
        i += 1
    if start < close_i:
        parts.append((start, close_i))
    return parts


def _literal_name(toks: list[Token], lo: int, hi: int) -> str | None:
    """The text of the string literal that makes up ``toks[lo:hi]``, else ``None``.

    ``.to_owned()``, ``.into()``, ``.to_string()`` and ``String::from(...)`` around the literal
    are allowed: they are how the page code writes the name of a parameter."""
    part = toks[lo:hi]
    if len(part) == 1 and part[0].kind == "str":
        return part[0].text
    if (
        len(part) == 5
        and part[0].kind == "str"
        and _is_punct(part[1], ".")
        and part[2].kind == "ident"
        and part[2].text in _STR_WRAPPERS
        and _is_punct(part[3], "(")
        and _is_punct(part[4], ")")
    ):
        return part[0].text
    if (
        len(part) == 7
        and _is_ident(part[0], "String")
        and _is_punct(part[1], ":")
        and _is_punct(part[2], ":")
        and _is_ident(part[3], "from")
        and _is_punct(part[4], "(")
        and part[5].kind == "str"
        and _is_punct(part[6], ")")
    ):
        return part[5].text
    return None


def _tuple_heads(
    toks: list[Token], pairs: dict[int, int], open_i: int
) -> set[str] | None:
    """The names in an array of ``("name", value)`` tuples that opens at ``open_i``.

    ``None`` when an element is not such a tuple or a name is not a literal."""
    close_i = pairs.get(open_i)
    if close_i is None:
        return None
    names: set[str] = set()
    for lo, hi in _split_args(toks, pairs, open_i, close_i):
        if not (_is_punct(toks[lo], "(") and pairs.get(lo) == hi - 1):
            return None
        parts = _split_args(toks, pairs, lo, hi - 1)
        if not parts:
            return None
        name = _literal_name(toks, *parts[0])
        if name is None:
            return None
        names.add(name)
    return names


def _strip_reference(
    toks: list[Token], pairs: dict[int, int], lo: int, hi: int
) -> tuple[int, int]:
    """``toks[lo:hi]`` without a leading ``&``, ``mut`` and ``Some(...)`` around it."""
    while lo < hi:
        tok = toks[lo]
        if _is_punct(tok, "&") or _is_ident(tok, "mut"):
            lo += 1
        elif (
            _is_ident(tok, "Some")
            and lo + 1 < hi
            and _is_punct(toks[lo + 1], "(")
            and pairs.get(lo + 1) == hi - 1
        ):
            lo, hi = lo + 2, hi - 1
        else:
            break
    return lo, hi


def _is_empty_constructor(toks: list[Token], lo: int, hi: int) -> bool:
    """Whether ``toks[lo:hi]`` is a path call such as ``Args::new()`` or ``Params::default()``."""
    if hi - lo < 5:
        return False
    if not (
        _is_punct(toks[hi - 1], ")")
        and _is_punct(toks[hi - 2], "(")
        and toks[hi - 3].kind == "ident"
        and toks[hi - 3].text in {"new", "default"}
    ):
        return False
    return all(tok.kind == "ident" or _is_punct(tok, ":") for tok in toks[lo : hi - 3])


def _expression_names(
    toks: list[Token], pairs: dict[int, int], lo: int, hi: int, resolve: Resolver
) -> set[str] | None:
    """The parameter names that the expression ``toks[lo:hi]`` stands for, else ``None``."""
    lo, hi = _strip_reference(toks, pairs, lo, hi)
    if lo >= hi:
        return set()
    if hi - lo == 1 and toks[lo].kind == "ident":
        return set() if toks[lo].text == "None" else resolve(toks[lo].text)
    if _is_empty_constructor(toks, lo, hi):
        return set()
    for i in range(lo, hi):
        if not _is_punct(toks[i], "[") or pairs.get(i, hi) >= hi:
            continue
        before = toks[i - 1] if i > lo else None
        indexing = before is not None and (
            before.kind in {"ident", "number", "str"}
            or _is_punct(before, ")")
            or _is_punct(before, "]")
        )
        if not indexing:
            return _tuple_heads(toks, pairs, i)
    return None


def _resolve_variable(
    toks: list[Token], pairs: dict[int, int], name: str, before: int, floor: int
) -> set[str] | None:
    """The parameter names that the local variable ``name`` holds at index ``before``.

    The variable is the last ``let name`` after index ``floor``. Its names are those of the
    initializer plus every ``name.insert("literal", ...)`` between the ``let`` and ``before``.
    Any other use of the variable in between, such as handing it to a function, makes the answer
    unknown (``None``)."""
    bind = None
    for i in range(before - 1, floor, -1):
        if not _is_ident(toks[i], name) or _is_punct(toks[i - 1], "."):
            continue
        j = i - 1
        if _is_ident(toks[j], "mut"):
            j -= 1
        if j > floor and _is_ident(toks[j], "let"):
            bind = i
            break
    if bind is None:
        return None

    def skip_group(i: int) -> int:
        tok = toks[i]
        if tok.kind == "punct" and tok.text in _OPENERS and i in pairs:
            return pairs[i] + 1
        return i + 1

    i = bind + 1
    while i < before and not (_is_punct(toks[i], "=") or _is_punct(toks[i], ";")):
        i = skip_group(i)
    if i >= before or _is_punct(toks[i], ";"):
        return None
    equals = i
    i = equals + 1
    while i < before and not _is_punct(toks[i], ";"):
        i = skip_group(i)
    if i >= before:
        return None
    semicolon = i
    names = _expression_names(toks, pairs, equals + 1, semicolon, lambda _name: None)
    if names is None:
        return None
    names = set(names)
    i = semicolon + 1
    while i < before:
        tok = toks[i]
        if not _is_ident(tok, name) or _is_punct(toks[i - 1], "."):
            i += 1
            continue
        inserts = (
            i + 3 < before
            and _is_punct(toks[i + 1], ".")
            and _is_ident(toks[i + 2], "insert")
            and _is_punct(toks[i + 3], "(")
        )
        if not inserts:
            return None
        close_i = pairs.get(i + 3)
        parts = _split_args(toks, pairs, i + 3, close_i) if close_i is not None else []
        literal = _literal_name(toks, *parts[0]) if parts else None
        if literal is None or close_i is None:
            return None
        names.add(literal)
        i = close_i + 1
    return names


def _fn_bodies(toks: list[Token], pairs: dict[int, int]) -> list[tuple[int, int]]:
    """The ``(open, close)`` token indices of the body of each ``fn`` that has one."""
    bodies: list[tuple[int, int]] = []
    for i, tok in enumerate(toks):
        if not _is_ident(tok, "fn"):
            continue
        j = i + 1
        while j < len(toks):
            nxt = toks[j]
            if nxt.kind == "punct" and nxt.text in {"(", "["} and j in pairs:
                j = pairs[j] + 1
                continue
            if _is_punct(nxt, "{"):
                if j in pairs:
                    bodies.append((j, pairs[j]))
                break
            if nxt.kind == "punct" and nxt.text in {";", ")", "]", "}"}:
                break
            j += 1
    return bodies


def _enclosing_body(bodies: list[tuple[int, int]], index: int) -> int | None:
    """The opening brace index of the innermost function body that holds ``index``."""
    best: int | None = None
    for open_i, close_i in bodies:
        if open_i < index < close_i and (best is None or open_i > best):
            best = open_i
    return best


def _enclosing_open(toks: list[Token], pairs: dict[int, int], index: int) -> int | None:
    """The index of the bracket that opens the group that holds ``index``."""
    i = index - 1
    while i >= 0:
        tok = toks[i]
        if tok.kind == "punct" and tok.text in _CLOSERS and i in pairs:
            i = pairs[i] - 1
            continue
        if tok.kind == "punct" and tok.text in _OPENERS:
            return i
        i -= 1
    return None


def _call_params(
    toks: list[Token], pairs: dict[int, int], k: int, resolve: Resolver
) -> tuple[bool, set[str] | None]:
    """Whether the string literal at index ``k`` is the key of an i18n call, and the names that
    the call passes (``None`` when they cannot be known)."""
    prev = toks[k - 1]
    if k >= 2 and _is_punct(prev, "(") and toks[k - 2].kind == "ident":
        name = toks[k - 2].text
        if (
            k >= 5
            and _is_punct(toks[k - 3], ":")
            and _is_punct(toks[k - 4], ":")
            and (toks[k - 5].text, name) in _RS_PATH_CALLEES
        ):
            index = _RS_PATH_CALLEES[(toks[k - 5].text, name)]
        elif name in _RS_CALLEES:
            index = _RS_CALLEES[name]
        else:
            return False, None
        nxt = toks[k + 1] if k + 1 < len(toks) else None
        close_i = pairs.get(k - 1)
        if nxt is None or close_i is None:
            return False, None
        if not (_is_punct(nxt, ",") or _is_punct(nxt, ")")):
            return False, None
        parts = _split_args(toks, pairs, k - 1, close_i)
        if index is None:
            # The callee takes no parameters: a call with more arguments is not this callee.
            return True, set() if len(parts) <= 2 else None
        if len(parts) <= index:
            return True, None
        lo, hi = parts[index]
        return True, _expression_names(toks, pairs, lo, hi, resolve)
    if (
        k >= 3
        and _is_punct(prev, ":")
        and toks[k - 2].kind == "ident"
        and toks[k - 2].text in _RS_KEY_FIELDS
        and not _is_punct(toks[k - 3], ":")
    ):
        open_i = _enclosing_open(toks, pairs, k)
        if (
            open_i is None
            or open_i == 0
            or not _is_punct(toks[open_i], "{")
            or toks[open_i - 1].kind != "ident"
            or open_i not in pairs
        ):
            return False, None
        for lo, hi in _split_args(toks, pairs, open_i, pairs[open_i]):
            if not _is_ident(toks[lo], "params"):
                continue
            if hi - lo == 1:
                return True, resolve("params")
            if _is_punct(toks[lo + 1], ":"):
                return True, _expression_names(toks, pairs, lo + 2, hi, resolve)
        return False, None
    return False, None


def _rust_call_sites(src: str) -> list[tuple[int, str, set[str] | None]]:
    """``(line, key, provided)`` of each i18n call in ``src`` outside test code.

    ``provided`` is the set of parameter names the call passes, or ``None`` when the source does
    not say (a variable that is built elsewhere, a spread, a dynamic name)."""
    everything = tokens(src)
    flags = test_flags(everything)
    kept = [i for i, tok in enumerate(everything) if tok.kind != "comment"]
    toks = [everything[i] for i in kept]
    in_test = [flags[i] for i in kept]
    pairs = _bracket_pairs(toks)
    bodies = _fn_bodies(toks, pairs)
    sites: list[tuple[int, str, set[str] | None]] = []
    for k, tok in enumerate(toks):
        if tok.kind != "str" or in_test[k] or k < 1:
            continue
        floor = _enclosing_body(bodies, k)

        def resolve(
            name: str, k: int = k, floor: int | None = floor
        ) -> set[str] | None:
            if floor is None:
                return None
            return _resolve_variable(toks, pairs, name, k, floor)

        is_call, provided = _call_params(toks, pairs, k, resolve)
        if is_call:
            sites.append((tok.line, tok.text, provided))
    return sites


def _collect_rust(
    placeholders: dict[str, set[str]], known_keys: set[str], root: Path = ROOT
) -> list[dict[str, Any]]:
    """The mismatches of the i18n calls in the Rust sources of ``RUST_SRC_GLOBS`` under ``root``."""
    issues: list[dict[str, Any]] = []
    for path in rust_sources(root, RUST_SRC_GLOBS):
        rel = path.relative_to(root).as_posix()
        src = path.read_text(encoding="utf-8", errors="ignore")
        for lineno, key, provided in _rust_call_sites(src):
            if key not in known_keys and not _KEY_SHAPE_RE.match(key):
                continue
            issue = _judge(rel, lineno, key, provided, placeholders, known_keys)
            if issue is not None:
                issues.append(issue)
    return issues


def _scan_web() -> list[dict[str, Any]]:
    """Scan Web UI JS and Rust sources; ``en.json`` 存在性由 ``main()`` 开头检查。"""
    en = WEB_LOCALES_DIR / "en.json"
    flat = _flatten(_load_json(en))
    placeholders = {k: _placeholders_in(v) for k, v in flat.items()}
    files: list[Path] = []
    if WEB_JS_DIR.is_dir():
        files.extend(
            p for p in sorted(WEB_JS_DIR.glob("*.js")) if ".min." not in p.name
        )
    known = set(flat.keys())
    issues = _collect_surface("web", files, placeholders, known)
    issues.extend(_collect_rust(placeholders, known, ROOT))
    return issues


def _scan_vscode() -> list[dict[str, Any]]:
    """Scan VS Code 扩展源码；``en.json`` 存在性由 ``main()`` 开头检查。"""
    en = VSCODE_LOCALES_DIR / "en.json"
    flat = _flatten(_load_json(en))
    placeholders = {k: _placeholders_in(v) for k, v in flat.items()}
    targets = (
        "webview-ui.js",
        "slash-commands.js",
        "webview-settings-ui.js",
        "webview-notify-core.js",
        "webview.ts",
        "extension.ts",
        "notification-providers.ts",
        "applescript-executor.ts",
        "i18n.js",
    )
    files = [VSCODE_PKG_DIR / name for name in targets]
    return _collect_surface("vscode", files, placeholders, set(flat.keys()))


def scan() -> dict[str, list[dict[str, Any]]]:
    return {
        "web": _scan_web(),
        "vscode": _scan_vscode(),
    }


def _format_human(report: dict[str, list[dict[str, Any]]]) -> str:
    lines: list[str] = []
    for label, issues in report.items():
        lines.append(f"[{label}] {len(issues)} param-signature issue(s)")
        for it in issues[:50]:
            parts = []
            if it["missing"]:
                parts.append("missing=" + ",".join(it["missing"]))
            if it["extra"]:
                parts.append("extra=" + ",".join(it["extra"]))
            if not parts:
                parts.append(it["kind"])
            lines.append(
                f"  • {it['file']}:{it['line']}  key={it['key']}  {' '.join(parts)}"
            )
        if len(issues) > 50:
            lines.append(f"  ...({len(issues) - 50} more)")
    return "\n".join(lines) if lines else "No issues."


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="有不一致就以退出码 1 结束（默认只警告，退出码 0）。",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="输出 JSON，不输出给人看的报告。",
    )
    args = parser.parse_args(argv)

    required_paths = [
        (WEB_LOCALES_DIR / "en.json", "Web UI 源 locale"),
        (VSCODE_LOCALES_DIR / "en.json", "VS Code 源 locale"),
    ]
    missing = [(path, label) for path, label in required_paths if not path.is_file()]
    if missing:
        print("ERROR: source locale file not found:", file=sys.stderr)
        for path, label in missing:
            try:
                rel = path.relative_to(ROOT).as_posix()
            except ValueError:
                rel = str(path)
            print(
                f"  - {label}: {rel}\n    Absolute path: {path}",
                file=sys.stderr,
            )
        print(
            "\nThe script reads every key and placeholder from these files, so "
            "a missing file is an error, not a pass.\n"
            "If a refactor moved them, update WEB_LOCALES_DIR and "
            "VSCODE_LOCALES_DIR at the top of this script,\n"
            "and the matching path in the tools job of .github/workflows/test.yml.",
            file=sys.stderr,
        )
        return 2

    try:
        report = scan()
    except Exception as exc:
        print(f"check_i18n_param_signatures: scan failed: {exc}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True))
    else:
        print(_format_human(report))

    total = sum(len(v) for v in report.values())
    if total > 0 and args.strict:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
