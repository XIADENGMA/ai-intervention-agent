"""Record vectors for the `pathlib` calls of `open_config_file`.

The route turns the `path` of a request into `Path(raw).expanduser().resolve()`, and the allow-list
into `Path(str(config_file)).resolve()`. The recorder runs them on a temp tree with links, loops,
dangling links, files, missing parts and `..` after links. `HOME` varies for `~`. The editor name
that the route reports is `Path(editor_path).name`, which a third set covers for the POSIX and
Windows flavours of `PurePath`. A fourth set compares two resolved paths with `==`, which ignores
case in the Windows flavour only. It is the check of the allow-list.

`~user` is recorded for a user that does not exist only. A real user's home belongs to the host.
"""

from __future__ import annotations

import os
import sys
from collections.abc import Callable
from pathlib import Path, PurePosixPath, PureWindowsPath
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, tricky_strings, write_vectors

isolate_config()

from _host import ROOT, blur, built_tree, fill, in_directory, scoped_env  # noqa: E402

TREE: dict[str, Any] = {
    "dirs": [
        "real/sub",
        "home/.cfg",
        "cwd/inner",
        "gone",
        "locked/inside",
        "far/er/down",
    ],
    "files": {
        "real/file": ["", "644"],
        "real/sub/f.toml": ["x", "644"],
        "home/config.toml": ["", "644"],
        "locked/inside/x": ["", "644"],
        "far/er/down/file": ["", "644"],
    },
    "links": {
        "link": f"{ROOT}/real",
        "toreal": f"{ROOT}/link",
        "chain1": f"{ROOT}/chain2",
        "chain2": f"{ROOT}/chain1",
        "selfloop": f"{ROOT}/selfloop",
        "dangling": f"{ROOT}/missing",
        "tofile": f"{ROOT}/real/file",
        "real/rel": "sub",
        "real/up": "../home",
        "real/back": f"{ROOT}/real/sub/..",
        "real/sub/home": f"{ROOT}/home",
        "far/er/shortcut": "down",
        "far/er/out": "../../real",
        "cwd/uplink": "../real",
        "loopa/inner": f"{ROOT}/loopb",
        "loopb": f"{ROOT}/loopa/inner",
    },
    "locked": ["locked"],
}

LONG = "a" * 300

ABSOLUTE_TEXTS = [
    f"{ROOT}",
    f"{ROOT}/",
    f"{ROOT}/real",
    f"{ROOT}/real/",
    f"{ROOT}/real/./sub",
    f"{ROOT}/real/../home",
    f"{ROOT}/real/sub/../..",
    f"{ROOT}/real/sub/..",
    f"{ROOT}/link",
    f"{ROOT}/link/sub",
    f"{ROOT}/link/sub/f.toml",
    f"{ROOT}/link/../home",
    f"{ROOT}/link/../link/sub",
    f"{ROOT}/link/./sub/../file",
    f"{ROOT}/toreal/sub",
    f"{ROOT}/toreal/..",
    f"{ROOT}/real/file/..",
    f"{ROOT}/real/file/x",
    f"{ROOT}/real/file/../x",
    f"{ROOT}/tofile",
    f"{ROOT}/tofile/..",
    f"{ROOT}/tofile/x",
    f"{ROOT}/missing",
    f"{ROOT}/missing/a/b",
    f"{ROOT}/missing/../real",
    f"{ROOT}/missing/./a/../b",
    f"{ROOT}/dangling",
    f"{ROOT}/dangling/x",
    f"{ROOT}/dangling/..",
    f"{ROOT}/chain1",
    f"{ROOT}/chain1/x",
    f"{ROOT}/chain1/..",
    f"{ROOT}/selfloop",
    f"{ROOT}/selfloop/x",
    f"{ROOT}/loopa",
    f"{ROOT}/loopa/inner",
    f"{ROOT}/loopa/inner/x",
    f"{ROOT}/real/rel",
    f"{ROOT}/real/rel/f.toml",
    f"{ROOT}/real/up",
    f"{ROOT}/real/up/config.toml",
    f"{ROOT}/real/up/..",
    f"{ROOT}/real/back",
    f"{ROOT}/real/back/file",
    f"{ROOT}/real/sub/home/config.toml",
    f"{ROOT}/real/sub/home/..",
    f"{ROOT}/far/er/shortcut/file",
    f"{ROOT}/far/er/out/file",
    f"{ROOT}/far/er/out/..",
    f"{ROOT}/locked",
    f"{ROOT}/locked/inside/x",
    f"{ROOT}/locked/nothing/x",
    f"{ROOT}//real//sub",
    f"{ROOT}///real",
    f"{ROOT}/{LONG}",
    f"{ROOT}/{LONG}/x",
    f"{ROOT}/real/{LONG}/..",
    "/",
    "/..",
    "/../..",
    "//",
    "///x",
    "//x",
    "/./",
    "/nonexistent-aiia/x",
    f"{ROOT}/real/\x00",
    f"{ROOT}/missing/\x00/x",
    f"{ROOT}/real/ünï",
]

# Relative texts run in a working directory that is deep enough for the `..` that they hold to
# stay inside the tree: an answer that names the parent of the temp dir belongs to the host.
RELATIVE_IN_CWD = [
    "inner",
    "./inner",
    "inner/",
    "../real",
    "../link/sub",
    "../cwd/inner",
    "uplink",
    "uplink/file",
    "uplink/..",
    "x",
    "x/y/z",
    ".",
    "..",
    "inner/../..",
    "./.",
    "",
    "~",
    "a\x00b",
    "\x00",
    "ünï/çødé",
]

RELATIVE_IN_DEEP = [
    "file",
    "../down",
    "../../er",
    "../../..",
    "../../../real",
    "../../../link/sub",
    "../../../missing/..",
    "../shortcut/file",
    "../out/file",
    "../out/..",
    "../../out",
    ".",
    "",
    "..",
]

# A working directory that was removed after the program went there. Only an absolute path can
# still be resolved.
RELATIVE_IN_REMOVED = ["x", "./x", "..", "", "~", "x/y"]

EXPAND_TEXTS = [
    "~",
    "~/",
    "~//",
    "~/x",
    "~//x",
    "~/./x",
    "~/../x",
    "~/.cfg",
    "~/config.toml",
    "~/../real",
    "~/../real/sub",
    "~/missing/a",
    "~x",
    "~nosuchuseraiia",
    "~nosuchuseraiia/x",
    "~nosuchuseraiia/",
    "./~",
    "./~/x",
    ".//~",
    "a/~",
    "a/~/x",
    "~~",
    "~ ",
    " ~",
    " ~/x",
    "~\t",
    "/~",
    "/~/x",
    f"{ROOT}/~",
    "//~",
    "~\x00x",
    "~/\x00",
    "ünï",
    "~/ünï",
    "~ünï",
    "",
    "plain",
    "plain/~",
]

HOMES: list[str] = [
    f"{ROOT}/home",
    f"{ROOT}/home/",
    f"{ROOT}/home//",
    f"{ROOT}/link",
    f"{ROOT}/dangling",
    f"{ROOT}/chain1",
    f"{ROOT}/missing",
    "/",
    "//",
    "///",
    "",
    "rel/home",
    "inner",
    ".",
    "~",
    "~weird",
    f"{ROOT}/home/../real",
    "/usr/../",
    "ünï",
]

NAME_TEXTS = [
    "",
    ".",
    "..",
    "...",
    "/",
    "//",
    "a",
    "a/",
    "a/.",
    "a/..",
    "a//b",
    "a/./b",
    "/a",
    "//a",
    "///a",
    "/a/b/",
    "/usr/bin/code",
    "/usr/bin/code.cmd",
    "./code",
    "~",
    "~/x",
    "a b/c d",
    "ünï/çødé",
    "x.tar.gz",
    ".hidden",
    "dir/.hidden/",
    "C:",
    "C:a",
    "C:/",
    "C:/a",
    "C:\\",
    "C:\\a",
    "C:\\a\\b.exe",
    "C:a\\b",
    "a\\b",
    "a\\\\b",
    "a\\.\\b",
    "a\\..",
    "\\a",
    "\\\\a",
    "\\\\server\\share",
    "\\\\server\\share\\",
    "\\\\server\\share\\a",
    "\\\\server\\share\\a\\b.exe",
    "//server/share/a",
    "\\\\?\\C:\\a",
    "\\\\?\\UNC\\server\\share\\a",
    "\\\\.\\device\\a",
    "1:a",
    "é:a",
    "a:b",
    "x/y\\z",
    "x\\y/z.exe",
    *tricky_strings(15, 120, 10),
]

MANAGED = ["HOME"]

# The allow-list check is `candidate in allowed_paths`, which compares two `Path` values that
# `resolve()` made. The pool holds spellings that differ by case only, by one letter, by drive
# and by share, and letters whose lower case has a rule of its own (final sigma, dotted capital I).
SAME_TEXTS = [
    "/a/b",
    "/a/B",
    "/A/b",
    "/a/b/c",
    "/ä/ö",
    "/Ä/Ö",
    "/ß",
    "/SS",
    "/ss",
    "/İ",
    "/ΑΣ",
    "/ας",
    "/ασ",
    "C:\\a\\b",
    "c:\\a\\b",
    "C:\\A\\B",
    "C:\\a\\b.exe",
    "C:\\a\\B.EXE",
    "D:\\a\\b",
    "\\\\server\\share\\a",
    "\\\\SERVER\\Share\\A",
    "\\\\server\\share2\\a",
    "C:\\Ä",
    "C:\\ä",
    "C:\\ΑΣ",
    "C:\\ας",
]


def attempt(call: Callable[[str], Path], text: str, root: Path) -> dict[str, Any]:
    """The path that `call(text)` returns, or a mark that it raised."""
    try:
        return {"path": blur(str(call(text)), root)}
    except Exception:
        return {"error": True}


def resolve_cases(root: Path) -> list[dict[str, Any]]:
    cases = []
    plan: list[tuple[str | None, list[str]]] = [
        ("cwd", [*ABSOLUTE_TEXTS, *RELATIVE_IN_CWD]),
        ("far/er/down", [*ABSOLUTE_TEXTS[:30], *RELATIVE_IN_DEEP]),
        (None, [*ABSOLUTE_TEXTS, *RELATIVE_IN_REMOVED]),
    ]
    for cwd, texts in plan:
        for text in texts:
            asked = fill(text, root)
            if cwd is None:
                # The working directory was removed after the program went there.
                with scoped_env({}, MANAGED), in_directory(root / "gone"):
                    (root / "gone").rmdir()
                    out = attempt(lambda text: Path(text).resolve(), asked, root)
                (root / "gone").mkdir()
            else:
                with scoped_env({}, MANAGED), in_directory(root / cwd):
                    out = attempt(lambda text: Path(text).resolve(), asked, root)
            cases.append({"in": {"text": text, "cwd": cwd}, "out": out})
    return cases


def expand_cases(root: Path) -> list[dict[str, Any]]:
    cases = []
    for home in HOMES:
        env = {"HOME": fill(home, root)}
        for text in EXPAND_TEXTS:
            asked = fill(text, root)
            with scoped_env(env, MANAGED), in_directory(root / "cwd"):
                out = attempt(
                    lambda text: Path(text).expanduser().resolve(), asked, root
                )
            cases.append({"in": {"text": text, "home": home, "cwd": "cwd"}, "out": out})
    return cases


def name_cases() -> dict[str, list[list[str]]]:
    return {
        "posix": [[text, PurePosixPath(text).name] for text in NAME_TEXTS],
        "windows": [[text, PureWindowsPath(text).name] for text in NAME_TEXTS],
    }


def same_cases() -> dict[str, list[list[Any]]]:
    """`Path(a) == Path(b)` for every pair of the pool, each side as `str(path)` gives it."""
    out: dict[str, list[list[Any]]] = {}
    for flavor, kind in (("posix", PurePosixPath), ("windows", PureWindowsPath)):
        texts = sorted({str(kind(text)) for text in SAME_TEXTS})
        out[flavor] = [[a, b, kind(a) == kind(b)] for a in texts for b in texts]
    return out


def main() -> None:
    with built_tree(TREE) as root:
        # Every part of a case has to be in the tree before the first one runs.
        assert os.path.realpath(root) == str(root)
        data = {
            "tree": TREE,
            "resolve": resolve_cases(root),
            "expand": expand_cases(root),
            "name": name_cases(),
            "same": same_cases(),
        }
    write_vectors("system_host_pathlib", data)


if __name__ == "__main__":
    main()
