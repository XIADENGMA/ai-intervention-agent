#!/usr/bin/env python3
"""List the slots of `Seams` and the code that fills each one.

usage: python3 tools/ui-dev/seam-audit.py [REPO]

A slot is filled when some code runs `ctx.update_seams(|seams| seams.<slot> = ...)`. The sites in
files that only tests or browser probes use (`tests.rs`, `fakes.rs`, `probe.rs`, `exports.rs`)
are marked `(test)`. A slot with no site, or only `(test)` sites, still holds its recording double
in the page.
"""

import pathlib
import re
import sys

TEST_FILES = {"tests.rs", "fakes.rs", "probe.rs", "exports.rs"}
INLINE_TESTS = re.compile(r"#\[cfg\(test\)\]\s*mod\s+\w+\s*\{")

root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ".") / "crates/aiia-ui/src"
text = (root / "seams.rs").read_text()
body = text[text.index("pub struct Seams {") :]
body = body[: body.index("\n}\n")]
slots = re.findall(r"pub (\w+): Rc<(?:dyn )?(\w+)>", body)

sites: dict[str, list[tuple[str, bool]]] = {}
for path in sorted(root.rglob("*.rs")):
    if path.name == "seams.rs":
        continue
    source = path.read_text()
    # Cut at a test module that has a body. A line `#[cfg(test)] mod tests;` only names a file,
    # and the `init` of the slice may come after it.
    inline = INLINE_TESTS.search(source)
    if inline:
        source = source[: inline.start()]
    # A comment that shows how to fill a slot does not fill it.
    source = "\n".join(
        line for line in source.splitlines() if not line.lstrip().startswith("//")
    )
    is_test = path.name in TEST_FILES
    for match in re.finditer(r"seams\.(\w+)\s*=", source):
        sites.setdefault(match.group(1), []).append(
            (str(path.relative_to(root)), is_test)
        )

unfilled = 0
for name, trait in slots:
    found = sites.get(name, [])
    real = [site for site, is_test in found if not is_test]
    shown = [site if not is_test else f"{site} (test)" for site, is_test in found]
    if not real:
        unfilled += 1
    print(
        f"{name:18} {trait:20} {', '.join(shown) if shown else '-- not filled'}{'' if real else '   <-- double'}"
    )
print(f"{unfilled} of {len(slots)} slots hold a double")
