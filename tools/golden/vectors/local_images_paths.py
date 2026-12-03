"""Record the path rules of `local_images.py`.

`local_images_uri` holds the two sets that need no files:

- `file_uri`: `file_uri_to_path` for a URI, as a table over two platforms. `posix` is this host.
  `nt` runs the same function with `os.name == "nt"` and `PureWindowsPath` in place of `Path`,
  which gives what `WindowsPath` prints. The code is the same on every host except for these two
  names, so the table tells what a Windows build must print.
- `path_text`: `str(Path(text))` on both platforms, which the Rust port has to spell by hand.

`local_images_paths` holds the sets that run in a tree of files. `trees` has the trees, so that
the Rust test builds the same ones.

- `real_path`: `_realpath` of a path in a tree of links, loops and missing parts.
- `is_inside`: `_is_inside(path, root)` in the same tree.
- `resolve_allowed_dirs`: the allowed folders for a setting, the roots of a client, a working
  directory, a home and the temporary folders. The working directory, the home and the temporary
  folders are given to the function, so that no case reads the environment of the recorder.

A path in a tree uses `<root>` for the folder of the tree, in a case and in a result. Each case
runs under two roots of different lengths, and the recorder stops if the results differ, because
the Rust test runs under a root of its own.
"""

from __future__ import annotations

import random
import types
from collections.abc import Callable
from pathlib import Path, PurePosixPath, PureWindowsPath
from typing import Any
from unittest import mock

from _local_images_tree import ROOT, blur, fill, tree
from _uploads_blob import Blob
from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from ai_intervention_agent import local_images as li  # noqa: E402

# --- file URIs ---------------------------------------------------------------------------------


def nt_file_uri_to_path(uri: str) -> str | None:
    """`file_uri_to_path` as it runs on Windows: the one place that reads `os.name` and `Path`."""
    with (
        mock.patch.object(li, "os", types.SimpleNamespace(name="nt")),
        mock.patch.object(li, "Path", PureWindowsPath),
    ):
        path = li.file_uri_to_path(uri)
    return None if path is None else str(path)


def posix_file_uri_to_path(uri: str) -> str | None:
    path = li.file_uri_to_path(uri)
    return None if path is None else str(path)


def uris() -> list[str]:
    out = [
        "",
        "file:",
        "file:/",
        "file://",
        "file:///",
        "file:////",
        "file:///tmp/a.png",
        "file:///tmp/a%20b.png",
        "file:///tmp/a b.png",
        "file:///tmp//a.png",
        "file:///tmp/./a.png",
        "file:///tmp/../a.png",
        "file:///tmp/",
        "file:///tmp/a%2Fb.png",
        "file:///%2F",
        "file:///%2e%2e/a.png",
        "file:///tmp/a%00b.png",
        "file:///tmp/a%0Ab.png",
        "file:///tmp/a%5Cb.png",
        "file:///tmp/a\\b.png",
        "file:///tmp/%E4%B8%AD%E6%96%87.png",
        "file:///tmp/%FF.png",
        "file:///tmp/%C3.png",
        "file:///tmp/\u00e9.png",
        "file:///tmp/\U0001f600.png",
        "file:///tmp/a%.png",
        "file:///tmp/a%2.png",
        "file:///tmp/a%zz.png",
        "file:///tmp/a#frag",
        "file:///tmp/a?query",
        "file:///tmp/a?query#frag",
        "file:///tmp/a%23b",
        "file:///tmp/a%3Fb",
        "file://localhost/tmp/a.png",
        "file://LOCALHOST/tmp/a.png",
        "file://Localhost/tmp/a.png",
        "file://localhost./tmp/a.png",
        "file://localhost",
        "file://localhost/",
        "file://127.0.0.1/tmp/a.png",
        "file://host/share/a.png",
        "file://host",
        "file://host/",
        "file://server/C:/a.png",
        "file:////server/share/a.png",
        "file:///\\server\\share\\a.png",
        "file://localhost:80/tmp/a.png",
        "file://user@localhost/tmp/a.png",
        "file://user:pass@localhost/tmp/a.png",
        "file://[::1]/tmp/a.png",
        "file://[/tmp/a.png",
        "file://localhost[/tmp/a.png",
        "file://\u212a/tmp/a.png",
        "FILE:///tmp/a.png",
        "File:///tmp/a.png",
        "fIlE:///tmp/a.png",
        "\u017file:///tmp/a.png",
        "fi\u0130le:///tmp/a.png",
        "Fi\u212ale:///tmp/a.png",
        "file :///tmp/a.png",
        " file:///tmp/a.png",
        "\tfile:///tmp/a.png",
        "\nfile:///tmp/a.png",
        "\x00file:///tmp/a.png",
        "file:///tmp/a.png ",
        "file:///tmp/a.png\n",
        "file:\n///tmp/a.png",
        "file:/\t/tmp/a.png",
        "file:///t\nmp/a.png",
        "file:tmp/a.png",
        "file:/tmp/a.png",
        "file:a.png",
        "file:///C:/dir/a.png",
        "file:///c:/dir/a.png",
        "file:///C:",
        "file:///C:/",
        "file:///C:a.png",
        "file:///C:\\dir\\a.png",
        "file:///C%3A/dir/a.png",
        "file:///%43:/dir/a.png",
        "file:///C|/dir/a.png",
        "file:///1:/dir/a.png",
        "file:///\u00e9:/dir/a.png",
        "file:///ab:/dir/a.png",
        "file://localhost/C:/dir/a.png",
        "file://host/C:/dir/a.png",
        "file:////C:/dir/a.png",
        "file://///server/share/a.png",
        "file:///C:/dir/../a.png",
        "file:///C:/dir//a.png",
        "file:///C:/a%20b.png",
        "file:///C:/%E4%B8%AD.png",
        "file:///a:b",
        "file:///:/a",
        "file:///c:",
        "file:///z:/x",
        "http://example.com/a.png",
        "https://example.com/a.png",
        "ftp://host/a.png",
        "mailto:me@example.com",
        "data:text/plain,x",
        "/tmp/a.png",
        "tmp/a.png",
        "C:\\tmp\\a.png",
        "C:/tmp/a.png",
        "\\\\host\\share\\a.png",
        "//host/share/a.png",
        "file://%6C%6F%63%61%6C%68%6F%73%74/tmp/a.png",
        "file://local%68ost/tmp/a.png",
        "file:///tmp/a.png" + "x" * 3000,
        "file:///" + "a/" * 1500,
    ]
    rng = random.Random(41)
    schemes = ["file", "FILE", "file", "file", "http", ""]
    marks = ["://", ":///", ":/", ":", "://"]
    hosts = ["", "", "localhost", "LOCALHOST", "host", "localhost:80", "[::1]", "a.b"]
    firsts = ["/", "/", "/", "//", "///", "/C:/", "/c:\\", "/C:", "/%43:/", "/ "]
    pieces = [
        "tmp",
        "a b",
        "a%20b",
        "%2F",
        "%5C",
        "%00",
        "..",
        ".",
        "",
        "\u00e9",
        "%E4%B8%AD",
        "C:",
        "c|",
        "a\\b",
        "?q",
        "#f",
        "x.png",
    ]
    for _ in range(700):
        text = (
            rng.choice(schemes)
            + rng.choice(marks)
            + rng.choice(hosts)
            + rng.choice(firsts)
            + "/".join(rng.choice(pieces) for _ in range(rng.randint(0, 4)))
        )
        out.append(text)
    out.extend(tricky_strings(42, 60, 14))
    out.extend("file://" + text for text in tricky_strings(43, 60, 14))
    seen: set[str] = set()
    unique = []
    for text in out:
        if text not in seen:
            seen.add(text)
            unique.append(text)
    return unique


def record_file_uri() -> list[dict[str, Any]]:
    cases = []
    for uri in uris():
        cases.append(
            {"platform": "posix", "uri": uri, "out": posix_file_uri_to_path(uri)}
        )
        cases.append({"platform": "nt", "uri": uri, "out": nt_file_uri_to_path(uri)})
    return cases


# --- the text of a path ------------------------------------------------------------------------


def path_texts() -> list[str]:
    out = [
        "",
        ".",
        "..",
        "./",
        "./a",
        "a",
        "a/",
        "a//b",
        "a/./b",
        "a/../b",
        "a/b/..",
        "/",
        "//",
        "///",
        "////a",
        "/a",
        "//a",
        "///a",
        "/a/",
        "/a//b/./c/../d/",
        "/..",
        "\\",
        "\\a",
        "\\\\",
        "\\\\a",
        "\\\\a\\b",
        "\\\\a\\b\\",
        "\\\\a\\b\\c",
        "\\\\a\\\\b",
        "\\\\a\\b\\\\c",
        "//a/b",
        "//a/b/c",
        "//a",
        "//a/",
        "\\\\?\\C:\\x",
        "\\\\?\\C:",
        "\\\\?\\UNC\\server\\share\\x",
        "\\\\?\\UNC\\server\\share",
        "\\\\?\\UNC\\server",
        "\\\\?\\unc\\server\\share\\x",
        "\\\\?\\",
        "\\\\.\\COM1",
        "\\\\.\\C:\\x",
        "\\\\.\\",
        "\\\\.",
        "\\\\?",
        "C:",
        "C:\\",
        "C:/",
        "C:\\\\",
        "C:a",
        "C:a\\b",
        "C:\\a",
        "C:/a",
        "C://a",
        "C:\\a\\\\b",
        "C:\\a\\.\\b",
        "C:\\a\\..\\b",
        "c:\\a",
        "c:/a/b/",
        "1:\\a",
        "\u00e9:\\a",
        "ab:\\a",
        "a:b",
        "a:b:c",
        "C:..\\x",
        "C:.\\x",
        "/C:/a",
        "/c:/a",
        "\\C:\\a",
        "COM1",
        "nul",
        "a.",
        "a ",
        "a b",
        " a",
        "a:stream",
        "a/b:c",
        ":",
        "::",
        "a\x00b",
        "\x00",
        "a\\b/c\\d",
        "a/b\\c",
        "\u4e2d\u6587/\u00e9",
        "\U0001f600\\x",
        "x" * 300,
        "/" + "a/" * 300,
    ]
    rng = random.Random(44)
    pieces = [
        "a",
        "bc",
        "C:",
        "c:",
        ".",
        "..",
        "",
        "\\",
        "/",
        "//",
        "\\\\",
        "?",
        "UNC",
        "server",
        "share",
        "\u00e9",
    ]
    for _ in range(900):
        out.append("".join(rng.choice(pieces) for _ in range(rng.randint(0, 7))))
    out.extend(tricky_strings(45, 100, 10))
    seen: set[str] = set()
    unique = []
    for text in out:
        if text not in seen:
            seen.add(text)
            unique.append(text)
    return unique


def record_path_text() -> list[dict[str, Any]]:
    cases = []
    for text in path_texts():
        cases.append(
            {"platform": "posix", "text": text, "out": str(PurePosixPath(text))}
        )
        cases.append(
            {"platform": "nt", "text": text, "out": str(PureWindowsPath(text))}
        )
    return cases


# --- links, loops and missing parts ------------------------------------------------------------

TEXT = Blob(b"text").spec()

LINKS_TREE: dict[str, Any] = {
    "dirs": ["a", "a/b", "c", "d/e", "empty"],
    "files": {"a/f.txt": TEXT, "c/g.txt": TEXT, "d/e/h.txt": TEXT},
    "links": {
        "ln-a": "a",
        "ln-ab": "a/b",
        "ln-abs": "<root>/a",
        "ln-up": "a/b/..",
        "ln-file": "a/f.txt",
        "ln-nested": "ln-a",
        "ln-dangling": "nowhere",
        "ln-dangling-dir": "nowhere/sub",
        "loop1": "loop2",
        "loop2": "loop1",
        "self": "self",
        "a/up": "..",
        "a/b/up2": "../..",
        "chain1": "chain2",
        "chain2": "ln-a",
        "ln-root": "/",
        "ln-slashes": "<root>//a//b//",
        "ln-trailing": "a/",
        "ln-dots": "./a/./b/../b",
        "d/e/to-c": "../../c",
    },
}

REAL_PATHS = [
    "",
    "a",
    "a/b",
    "a/f.txt",
    "a/missing",
    "a/missing/deeper",
    "a/missing/../f.txt",
    "a/b/..",
    "a/b/../f.txt",
    "a/./b/./..",
    "a//b",
    "a/",
    "a/f.txt/",
    "a/f.txt/x",
    "a/f.txt/../g",
    "ln-a",
    "ln-a/",
    "ln-a/f.txt",
    "ln-a/b",
    "ln-a/missing",
    "ln-a/..",
    "ln-a/../c/g.txt",
    "ln-a/b/../f.txt",
    "ln-ab",
    "ln-ab/..",
    "ln-ab/../f.txt",
    "ln-abs",
    "ln-abs/f.txt",
    "ln-up",
    "ln-up/f.txt",
    "ln-file",
    "ln-file/",
    "ln-file/x",
    "ln-nested",
    "ln-nested/f.txt",
    "ln-dangling",
    "ln-dangling/x",
    "ln-dangling/../a",
    "ln-dangling-dir",
    "ln-dangling-dir/x",
    "loop1",
    "loop1/x",
    "loop1/../a",
    "loop2",
    "self",
    "self/x",
    "self/../a",
    "a/up",
    "a/up/a/f.txt",
    "a/b/up2",
    "a/b/up2/c/g.txt",
    "chain1",
    "chain1/f.txt",
    "chain2/b",
    "ln-root",
    "ln-root/",
    "ln-root/..",
    "ln-root/nonexistent-aiia-xyz",
    "ln-slashes",
    "ln-slashes/x",
    "ln-trailing",
    "ln-trailing/f.txt",
    "ln-dots",
    "ln-dots/up2",
    "d/e/to-c",
    "d/e/to-c/g.txt",
    "d/e/to-c/..",
    "d/e/../e/h.txt",
    "empty",
    "empty/..",
    "empty/../a",
    "a\x00b",
    "a/\x00",
    "\x00",
    "\u00e9/\u4e2d",
    "x" * 255,
    "a/" + "x" * 255,
]

BARE_PATHS = [
    "/",
    "//",
    "///",
    "////",
    "/.",
    "/./.",
    "/..",
    "/../..",
    "/nonexistent-aiia-xyz",
    "/nonexistent-aiia-xyz/",
    "/nonexistent-aiia-xyz/..",
    "/nonexistent-aiia-xyz/../..",
    "/nonexistent-aiia-xyz/a/b/../../c",
    "//nonexistent-aiia-xyz",
    "///nonexistent-aiia-xyz",
    "/nonexistent-aiia-xyz//a///b",
    "/\x00",
    "/a\x00",
]


def real_path_cases() -> list[str]:
    return [f"{ROOT}/{rel}" if rel else ROOT for rel in REAL_PATHS] + BARE_PATHS


def python_real_path(text: str, root: Path) -> str | None:
    path = li._realpath(Path(fill(text, root)))
    return None if path is None else blur(str(path), root)


def both_roots(
    spec: dict[str, Any], cases: list[Any], run: Callable[[Any, Path], Any]
) -> list[Any]:
    """Run every case under two roots and keep the result, which must be the same under both."""
    results = []
    with tree(spec) as short, tree(spec, extra_depth=30) as long:
        for case in cases:
            first, second = run(case, short), run(case, long)
            if first != second:
                raise SystemExit(
                    f"the root changes the result of {case!r}:\n{first!r}\n{second!r}"
                )
            results.append(first)
    return results


def record_real_path() -> list[dict[str, Any]]:
    cases = real_path_cases()
    outs = both_roots(LINKS_TREE, cases, python_real_path)
    return [{"path": path, "out": out} for path, out in zip(cases, outs, strict=True)]


# --- inside ------------------------------------------------------------------------------------

INSIDE = [
    ("a", "a"),
    ("a/f.txt", "a"),
    ("a/b/x", "a"),
    ("a/b", "a/b"),
    ("a", "a/b"),
    ("c", "a"),
    ("ab", "a"),
    ("a/missing", "a"),
    ("a/missing/deeper", "a"),
    ("missing", "a"),
    ("a", "missing"),
    ("ln-a", "a"),
    ("ln-a/f.txt", "a"),
    ("ln-a/missing", "a"),
    ("a/f.txt", "ln-a"),
    ("ln-a/f.txt", "ln-a"),
    ("ln-abs/f.txt", "a"),
    ("ln-ab/x", "a/b"),
    ("ln-ab/x", "a"),
    ("ln-up/f.txt", "a"),
    ("ln-nested/f.txt", "a"),
    ("chain1/f.txt", "a"),
    ("ln-file", "a"),
    ("ln-file", "ln-file"),
    ("a/f.txt", "ln-file"),
    ("ln-dangling/x", "a"),
    ("ln-dangling/x", "ln-dangling"),
    ("loop1/x", "loop1"),
    ("loop1/x", "a"),
    ("self/x", "self"),
    ("ln-root/a", "a"),
    ("ln-root/a", ""),
    ("c/g.txt", ""),
    ("a/f.txt", ""),
    ("d/e/to-c/g.txt", "c"),
    ("d/e/to-c/g.txt", "d"),
    ("d/e/h.txt", "d/e"),
    ("a/up/c/g.txt", "c"),
    ("a/up/c/g.txt", "a"),
    ("empty", "empty"),
    ("empty/x", "empty"),
]


def python_is_inside(case: tuple[str, str], root: Path) -> bool:
    path, folder = case
    return li._is_inside(
        Path(fill(f"{ROOT}/{path}" if path else ROOT, root)),
        Path(fill(f"{ROOT}/{folder}" if folder else ROOT, root)),
    )


def record_is_inside() -> list[dict[str, Any]]:
    outs = both_roots(LINKS_TREE, INSIDE, python_is_inside)
    return [
        {"path": path, "root": folder, "out": out}
        for (path, folder), out in zip(INSIDE, outs, strict=True)
    ]


# --- allowed folders ---------------------------------------------------------------------------

DIRS_TREE: dict[str, Any] = {
    "dirs": [
        "proj",
        "proj/sub",
        "other",
        "home",
        "home/proj",
        "tmpA",
        "tmpB",
        "cwd",
        "cwd/rel",
        "cwd/rel/inner",
        "empty",
    ],
    "files": {"file.txt": TEXT, "cwd/f.txt": TEXT, "proj/p.txt": TEXT},
    "links": {
        "alias-proj": "proj",
        "alias-home": "home",
        "alias-tmpA": "tmpA",
        "alias-cwd": "cwd",
        "loop-a": "loop-b",
        "loop-b": "loop-a",
        "dangling": "missing",
        "alias-file": "file.txt",
        "cwd/to-proj": "../proj",
    },
}

SETTINGS: list[Any] = [
    None,
    "auto",
    "AUTO",
    "Auto",
    " auto ",
    ["auto"],
    ["AUTO", "auto"],
    ["auto", "<root>/other"],
    ["<root>/other", "auto"],
    ["auto", "auto", "auto"],
    [],
    "",
    [""],
    ["  "],
    ["", "auto"],
    5,
    1.5,
    True,
    {},
    {"auto": 1},
    ["a", 5],
    [5],
    [5, None],
    [None],
    "<root>/proj",
    ["<root>/proj"],
    ["<root>/proj", "<root>/proj"],
    ["<root>/proj", "<root>/alias-proj"],
    ["<root>/alias-proj", "<root>/proj"],
    ["<root>/proj/../proj/sub"],
    ["<root>/proj/./sub/.."],
    ["<root>/proj/"],
    ["<root>/proj//sub"],
    ["<root>/missing"],
    ["<root>/file.txt"],
    ["<root>/alias-file"],
    ["<root>/dangling"],
    ["<root>/loop-a"],
    ["<root>/empty"],
    ["/"],
    ["//"],
    ["///"],
    ["/", "<root>/proj"],
    ["<root>/proj/.."],
    ["~"],
    ["~/"],
    ["~/proj"],
    ["~\\proj"],
    ["~/missing"],
    ["~nosuchuser_zzzz"],
    ["~nosuchuser_zzzz/x"],
    ["proj"],
    ["rel"],
    ["rel/inner"],
    ["rel/../rel"],
    ["./rel"],
    ["../proj"],
    ["to-proj"],
    ["missing"],
    [".", "rel"],
    ["."],
    [".."],
    ["a\x00b"],
    ["<root>/proj", "a\x00b"],
    ["x" * 1025],
    ["x" * 1024],
    ["<root>/proj"] + ["<root>/missing"] * 31 + ["<root>/other"],
    ["<root>/missing"] * 32 + ["<root>/other"],
    [f"<root>/missing{n}" for n in range(40)],
    ["auto", "~", "rel", "<root>/proj"],
    ["<root>/proj", "auto", "~/proj"],
    ["\u00e9"],
    ["<root>/\u00e9"],
]

PLACES: list[dict[str, Any]] = [
    {
        "cwd": "<root>/cwd",
        "home": "<root>/home",
        "temp": ["<root>/tmpA", "<root>/tmpB"],
    },
    {"cwd": "<root>/cwd", "home": None, "temp": ["<root>/tmpA"]},
    {"cwd": None, "home": "<root>/home", "temp": ["<root>/tmpA"]},
    {"cwd": None, "home": None, "temp": ["<root>/tmpA"]},
    {"cwd": "<root>/home", "home": "<root>/home", "temp": ["<root>/tmpA"]},
    {"cwd": "<root>/alias-home", "home": "<root>/home", "temp": ["<root>/tmpA"]},
    {"cwd": "<root>/alias-cwd", "home": "<root>/home", "temp": ["<root>/alias-tmpA"]},
    {"cwd": "/", "home": "<root>/home", "temp": ["<root>/tmpA"]},
    {"cwd": "<root>/missing", "home": "<root>/home", "temp": ["<root>/tmpA"]},
    {"cwd": "<root>/proj", "home": "<root>/home", "temp": []},
    {
        "cwd": "<root>/cwd",
        "home": "<root>/home",
        "temp": ["<root>/tmpA", "<root>/alias-tmpA"],
    },
    {
        "cwd": "<root>/cwd",
        "home": "<root>/home",
        "temp": ["<root>/missing", "<root>/file.txt"],
    },
    {"cwd": "<root>/cwd", "home": "<root>/home", "temp": ["/", "<root>/tmpA"]},
    {"cwd": "<root>/cwd", "home": "<root>/home", "temp": "raise"},
]

CLIENT_ROOTS: list[list[str]] = [
    [],
    ["<root>/proj"],
    ["<root>/proj", "<root>/alias-proj"],
    ["<root>/alias-proj", "<root>/proj/sub"],
    ["<root>/missing"],
    ["<root>/file.txt"],
    ["<root>/missing", "<root>/proj"],
    ["/"],
    ["<root>/home"],
    ["<root>/cwd"],
    ["<root>/proj/../other"],
]


def resolve_cases() -> list[dict[str, Any]]:
    """Every setting with the first set of places and no roots, then the rest in turns."""
    cases = []
    for setting in SETTINGS:
        cases.append({"setting": setting, "roots": [], "places": PLACES[0]})
    rng = random.Random(46)
    for number, setting in enumerate(SETTINGS):
        for _ in range(3):
            cases.append(
                {
                    "setting": setting,
                    "roots": rng.choice(CLIENT_ROOTS),
                    "places": rng.choice(PLACES),
                }
            )
        if number % 4 == 0:
            for places in PLACES:
                cases.append({"setting": setting, "roots": [], "places": places})
    for roots in CLIENT_ROOTS:
        for places in PLACES:
            cases.append({"setting": "auto", "roots": roots, "places": places})
    return cases


def fill_value(value: Any, root: Path) -> Any:
    if isinstance(value, str):
        return fill(value, root)
    if isinstance(value, (list, tuple)):
        return [fill_value(item, root) for item in value]
    return value


def python_resolve(case: dict[str, Any], root: Path) -> Any:
    places = case["places"]
    cwd = None if places["cwd"] is None else Path(fill(places["cwd"], root))
    home = None if places["home"] is None else Path(fill(places["home"], root))

    def temp_dirs() -> list[Path]:
        if places["temp"] == "raise":
            raise FileNotFoundError(2, "No usable temporary directory found")
        return [Path(fill(item, root)) for item in places["temp"]]

    with (
        mock.patch.object(li, "safe_cwd", lambda: cwd),
        mock.patch.object(li, "safe_home", lambda: home),
        mock.patch.object(li, "_temp_dirs", temp_dirs),
    ):
        try:
            found = li.resolve_allowed_dirs(
                fill_value(case["setting"], root),
                [Path(fill(item, root)) for item in case["roots"]],
                cwd=cwd,
                home=home,
            )
        except FileNotFoundError:
            return {"error": True}
    return {"dirs": [blur(str(path), root) for path in found]}


def record_resolve() -> list[dict[str, Any]]:
    cases = resolve_cases()
    outs = both_roots(DIRS_TREE, cases, python_resolve)
    return [{**case, "out": out} for case, out in zip(cases, outs, strict=True)]


def main() -> None:
    write_vectors(
        "local_images_uri",
        {"file_uri": record_file_uri(), "path_text": record_path_text()},
    )
    write_vectors(
        "local_images_paths",
        {
            "trees": {"links": LINKS_TREE, "dirs": DIRS_TREE},
            "real_path": record_real_path(),
            "is_inside": record_is_inside(),
            "resolve_allowed_dirs": record_resolve(),
        },
    )


if __name__ == "__main__":
    main()
