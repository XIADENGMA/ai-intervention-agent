#!/usr/bin/env python3
"""List what fills the slots of `Seams` and what carries out each method of `BoardHooks`.

usage: python3 tools/ui-dev/seam-audit.py [--check] [REPO]

Slots. A slot is filled when some code runs `ctx.update_seams(|seams| seams.<slot> = ...)`. The
slot `hooks` holds a hub, and it is filled by the objects that code adds with `hooks.add(...)`.
Code that only tests or probes use does not count: the files `tests.rs`, `fakes.rs`, `probe.rs`
and `exports.rs`, a file that a parent declares with `#[cfg(test)] mod name;`, a module that is
`#[cfg(test)]`, and a module called `doubles`. Such a site is marked `(test)`. A slot with no other site still holds its recording double in the page.

Hooks. Each object that implements `BoardHooks` in code that counts is listed with the file that
adds it to the hub, and each method of the trait with the objects that define it. A method that no
object defines does nothing in the page. An object that implements the trait and is never added
is never called.

With `--check` the exit status is 1 when a slot holds a double, a method has no object, or an
object is not added.
"""

from __future__ import annotations

import pathlib
import re
import sys

TEST_FILES = {"tests.rs", "fakes.rs", "probe.rs", "exports.rs"}
TEST_MODULE = re.compile(
    r"(?:#\[cfg\(test\)\]\s*)?(?:pub\s+)?mod\s+(?:tests?|doubles)\s*\{"
)
TEST_DECLARATION = re.compile(
    r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;"
)
CAMEL = re.compile(r"\b[A-Z][A-Za-z0-9]*[a-z][A-Za-z0-9]*\b")
WRAPPERS = {"Rc", "Arc", "Box", "Some", "Self"}


def block_end(source: str, open_at: int) -> int:
    """The index after the brace that closes the one at `open_at`.

    Strings and character literals are skipped, so a brace in one does not count.
    """
    depth = 0
    at = open_at
    while at < len(source):
        ch = source[at]
        if ch == '"':
            at += 1
            while at < len(source) and source[at] != '"':
                at += 2 if source[at] == "\\" else 1
        elif ch == "'" and source[at + 1 : at + 3] in ("{'", "}'"):
            at += 2
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return at + 1
        at += 1
    return len(source)


def without_comments(source: str) -> str:
    return "\n".join(
        line for line in source.splitlines() if not line.lstrip().startswith("//")
    )


def strip_test_code(source: str) -> str:
    """Drop the comments, the test modules and the modules of doubles."""
    source = without_comments(source)
    while True:
        found = TEST_MODULE.search(source)
        if not found:
            return source
        end = block_end(source, found.end() - 1)
        source = source[: found.start()] + source[end:]


def test_files(root: pathlib.Path) -> set[pathlib.Path]:
    """The files that a parent declares as `#[cfg(test)] mod name;`."""
    found = set()
    for path in root.rglob("*.rs"):
        here = (
            path.parent
            if path.name in ("mod.rs", "lib.rs", "main.rs")
            else path.with_suffix("")
        )
        for match in TEST_DECLARATION.finditer(path.read_text()):
            for candidate in (
                here / f"{match.group(1)}.rs",
                here / match.group(1) / "mod.rs",
            ):
                if candidate.exists():
                    found.add(candidate)
    return found


def call_argument(source: str, open_at: int) -> str:
    """The text between the parenthesis at `open_at` and the one that closes it."""
    depth = 0
    for at in range(open_at, len(source)):
        if source[at] == "(":
            depth += 1
        elif source[at] == ")":
            depth -= 1
            if depth == 0:
                return source[open_at + 1 : at]
    return source[open_at + 1 :]


def type_of(expression: str) -> str | None:
    for name in CAMEL.findall(expression):
        if name not in WRAPPERS:
            return name
    return None


def added_objects(source: str) -> list[str]:
    """The types of the objects that `hooks.add(...)` receives in `source`."""
    found = []
    for match in re.finditer(r"\bhooks\s*\.\s*add\s*\(", source):
        argument = call_argument(source, match.end() - 1).strip()
        name = type_of(argument)
        if name is None and re.fullmatch(r"\w+", argument):
            definition = re.search(
                rf"\blet\s+(?:mut\s+)?{argument}\b[^;]*?=\s*([^;]*);", source, re.S
            )
            if definition:
                name = type_of(definition.group(1))
        found.append(name or f"?({argument})")
    return found


def implementations(source: str) -> list[tuple[str, list[str]]]:
    """The objects that implement `BoardHooks` in `source`, with the methods that each defines."""
    found = []
    pattern = r"\bimpl(?:<[^{]*?>)?\s+BoardHooks\s+for\s+(\w+)[^{]*\{"
    for match in re.finditer(pattern, source):
        end = block_end(source, match.end() - 1)
        body = source[match.end() : end]
        found.append((match.group(1), re.findall(r"\bfn\s+(\w+)\s*\(", body)))
    return found


def main() -> int:
    args = [arg for arg in sys.argv[1:] if not arg.startswith("--")]
    check = "--check" in sys.argv[1:]
    root = pathlib.Path(args[0] if args else ".") / "crates/aiia-ui/src"

    seams_text = (root / "seams.rs").read_text()
    body = seams_text[seams_text.index("pub struct Seams {") :]
    body = body[: body.index("\n}\n")]
    slots = re.findall(r"pub (\w+): Rc<(?:dyn )?(\w+)>", body)

    trait = seams_text[seams_text.index("pub trait BoardHooks {") :]
    trait = trait[: trait.index("\n}\n")]
    methods = re.findall(r"\bfn\s+(\w+)\s*\(", trait)

    declared_tests = test_files(root)
    sites: dict[str, list[tuple[str, bool]]] = {}
    added: list[tuple[str, str]] = []
    implemented: list[tuple[str, str, list[str]]] = []
    for path in sorted(root.rglob("*.rs")):
        if path.name == "seams.rs":
            continue
        name = str(path.relative_to(root))
        whole = path.read_text()
        if path.name in TEST_FILES or path in declared_tests:
            for match in re.finditer(r"seams\.(\w+)\s*=", without_comments(whole)):
                sites.setdefault(match.group(1), []).append((name, True))
            continue
        counted = strip_test_code(whole)
        for match in re.finditer(r"seams\.(\w+)\s*=", counted):
            sites.setdefault(match.group(1), []).append((name, False))
        for kind in added_objects(counted):
            added.append((kind, name))
        for kind, defined in implementations(counted):
            implemented.append((kind, name, defined))

    holes = 0
    for slot, trait_name in slots:
        found = sites.get(slot, [])
        real = [site for site, is_test in found if not is_test]
        shown = [site if not is_test else f"{site} (test)" for site, is_test in found]
        if slot == "hooks":
            real = [f"{kind} in {site}" for kind, site in added]
            shown = real
        if not real:
            holes += 1
        label = ", ".join(shown) if shown else "-- not filled"
        print(f"{slot:18} {trait_name:20} {label}{'' if real else '   <-- double'}")
    print(f"{holes} of {len(slots)} slots hold a double")

    print()
    print("objects added to `hooks` in code that counts:")
    added_types = {kind for kind, _ in added}
    loose = 0
    for kind, site in added:
        print(f"  {kind:22} added in {site}")
    for kind, site, _ in implemented:
        if kind not in added_types:
            loose += 1
            print(f"  {kind:22} implements BoardHooks in {site}   <-- never added")

    print()
    print("methods of `BoardHooks` and the objects that define them:")
    missing = 0
    for method in methods:
        owners = [kind for kind, _, defined in implemented if method in defined]
        if not owners:
            missing += 1
        print(
            f"  {method:24} {', '.join(owners) if owners else '-- no object   <-- nothing runs'}"
        )
    print(
        f"{missing} of {len(methods)} methods have no object, {loose} objects are never added"
    )

    if check and (holes or missing or loose):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
