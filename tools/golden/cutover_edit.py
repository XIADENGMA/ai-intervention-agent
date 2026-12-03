#!/usr/bin/env python3
"""Edit scenarios and golden files for the source cutover, and keep the edits in one place.

The cutover removes the Python product, the hand-written page scripts and the switch of the page
(`docs/rust-rewrite/briefs/w30-cutover-src.md`). Some scenarios ask for a file that is gone, or for a
file whose answer changed. This script edits them. Run it from the root of a checkout:

    python3 tools/golden/cutover_edit.py            # edit the files
    python3 tools/golden/cutover_edit.py --check    # fail when an edit is still to do

The edits are of three kinds.

1. Drop a step that names a removed script, and the exchange that the golden file recorded for it.
   The other exchanges stay byte for byte, so the answers of the kept files are still the ones of
   the Python oracle. The scenarios are hand formatted with one step to a line, so the edit is a
   removal of lines and nothing else moves.
2. Delete a scenario whose answers describe the Python server that had no WebAssembly files.
3. Add one `normalize_text` rule to the scenarios that read the page. The loader of the page
   carries the version of the build in `?v=`, which is twelve hex digits and changes with every
   build. The rule writes zeros there.

Scenarios that read the page are recorded again from the Rust server with
`cargo xtask contract record --rust`. This script does not touch their golden files.

Python 3.9 or later. It reads and writes JSON only.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCENARIOS = ROOT / "contract" / "scenarios"
GOLDEN = ROOT / "contract" / "golden"

# Steps that name a removed script (kind 1). The golden file loses the exchange of each step too,
# except for the scenarios in `RERECORDED`, whose golden file is written again.
DROP_STEPS: dict[str, list[str]] = {
    "static_js_encodings": [
        "app-head-none",
        "app-head-gzip",
        "app-head-br",
        "theme-br",
    ],
    "gap_system_pages_integration": ["multi_task_js"],
    "config_web_ui_static": ["script_with_version"],
    # The three files of the page now exist, so what Python answered (404) no longer holds, and the
    # bytes of the real files change with every build. `tests/s1b_wasm_route.rs` covers them.
    "s1b_wasm_wall": [
        "outside-boot",
        "outside-boot-versioned",
        "outside-app",
        "outside-module-br",
        "outside-boot-head",
        "outside-boot-html",
        "outside-script",
        "outside-token-boot",
        "outside-wrong-token-boot",
        "local-boot",
        "local-page",
    ],
}

# New `about` text for a scenario whose steps changed so much that the old text is not true.
NEW_ABOUT: dict[str, str] = {
    "s1b_wasm_wall": (
        "The token wall lets a client from outside reach everything below /static/js/ without a "
        "token, so an unknown name there is a 404 and not a 401. Other paths below /static/ and "
        "other routes still ask for it."
    ),
}

# Scenarios whose golden file is written again from the Rust server. Their steps are edited here
# (kind 1 and 3), their golden file is not.
RERECORDED = {
    "config_web_ui_static",
    "pages_index_default",
    "pages_index_ios_dismissed",
    "pages_index_language_en",
    "pages_index_language_unlisted",
    "pages_index_language_zh_cn",
    "pages_index_language_zh_tw",
    "pages_index_options",
    "pages_index_rate_limit",
    "pages_index_request_headers",
    "pages_index_wrong_method",
    "pages_index_zh_cn_ios_dismissed",
    "system_host_ios_dismiss_page",
    "webcore_method_not_allowed_page",
}

# Scenarios that read the body of the page (kind 3).
READS_PAGE_BODY = {
    "config_web_ui_static",
    "pages_index_default",
    "pages_index_ios_dismissed",
    "pages_index_language_en",
    "pages_index_language_unlisted",
    "pages_index_language_zh_cn",
    "pages_index_language_zh_tw",
    "pages_index_request_headers",
    "pages_index_zh_cn_ios_dismissed",
    "system_host_ios_dismiss_page",
}

# Scenarios to delete (kind 2).
DELETE = ["s1b_wasm_routes_off"]

RULE = (
    '{"pattern": "(/static/js/wasm/boot\\\\.js\\\\?v=)[0-9a-f]{12}(\\")", '
    '"replace": "${1}000000000000${2}"}'
)
RULE_KEY = "static/js/wasm/boot"


def scenario_path(name: str) -> Path:
    return SCENARIOS / f"{name}.json"


def golden_path(name: str) -> Path:
    return GOLDEN / f"{name}.json"


def step_id(line: str) -> str | None:
    found = re.search(r'"id":\s*"([^"]+)"', line)
    return found.group(1) if found else None


def drop_step_lines(text: str, ids: list[str]) -> str:
    """The scenario text without the lines of the steps `ids`. One step is one line."""
    lines = text.split("\n")
    kept = []
    removed = set()
    for line in lines:
        found = step_id(line)
        if found in ids and line.lstrip().startswith("{"):
            removed.add(found)
            continue
        kept.append(line)
    missing = [i for i in ids if i not in removed]
    if missing:
        raise SystemExit(f"steps not found as one line each: {missing}")
    # A step that was last leaves a comma on the line before the closing bracket.
    for index, line in enumerate(kept):
        closes = index + 1 < len(kept) and kept[index + 1].strip() in ("]", "],")
        if line.rstrip().endswith(",") and closes:
            kept[index] = line.rstrip()[:-1]
    return "\n".join(kept)


def add_rule(text: str) -> str:
    """Add the rule after the last rule of `normalize_text`."""
    if RULE_KEY in text:
        return text
    lines = text.split("\n")
    start = next(i for i, line in enumerate(lines) if '"normalize_text"' in line)
    end = next(i for i in range(start, len(lines)) if lines[i].strip() in ("],", "]"))
    last = lines[end - 1]
    if not last.rstrip().endswith("}"):
        raise SystemExit("the last rule of normalize_text is not one line")
    lines[end - 1] = last.rstrip() + ","
    indent = last[: len(last) - len(last.lstrip())]
    lines.insert(end, indent + RULE)
    return "\n".join(lines)


def set_about(text: str, about: str) -> str:
    lines = text.split("\n")
    for index, line in enumerate(lines):
        if line.lstrip().startswith('"about"'):
            indent = line[: len(line) - len(line.lstrip())]
            tail = "," if line.rstrip().endswith(",") else ""
            lines[index] = (
                f'{indent}"about": {json.dumps(about, ensure_ascii=False)}{tail}'
            )
            return "\n".join(lines)
    raise SystemExit("no about line")


def round_trip_flavor(text: str, data: object) -> bool | None:
    """`ensure_ascii` of the dump that gives the text back, or None for a hand formatted file."""
    for ensure_ascii in (False, True):
        if json.dumps(data, indent=2, ensure_ascii=ensure_ascii) + "\n" == text:
            return ensure_ascii
    return None


def edited_scenario(name: str) -> str:
    text = scenario_path(name).read_text(encoding="utf-8")
    data = json.loads(text)
    flavor = round_trip_flavor(text, data)
    if flavor is not None:
        # A file that the dump of `json` writes back byte for byte is edited as data.
        if name in DROP_STEPS:
            ids = set(DROP_STEPS[name])
            data["steps"] = [s for s in data["steps"] if s.get("id") not in ids]
        if name in READS_PAGE_BODY:
            raise SystemExit(f"{name} is formatted by a dump: add its rule by hand")
        if name in NEW_ABOUT:
            data["about"] = NEW_ABOUT[name]
        return json.dumps(data, indent=2, ensure_ascii=flavor) + "\n"
    if name in DROP_STEPS:
        present = [i for i in DROP_STEPS[name] if f'"id": "{i}"' in text]
        if present:
            text = drop_step_lines(text, present)
    if name in READS_PAGE_BODY:
        text = add_rule(text)
    if name in NEW_ABOUT:
        text = set_about(text, NEW_ABOUT[name])
    json.loads(text)
    return text


def edited_golden(name: str) -> str | None:
    """The golden text without the exchanges of the dropped steps, or None when nothing changes."""
    path = golden_path(name)
    raw = path.read_text(encoding="utf-8")
    data = json.loads(raw)
    ensure_ascii = round_trip_flavor(raw, data)
    if ensure_ascii is None:
        raise SystemExit(f"{path} does not round trip, so it is not edited")
    ids = set(DROP_STEPS[name])
    before = len(data["exchanges"])
    data["exchanges"] = [e for e in data["exchanges"] if e.get("step") not in ids]
    if len(data["exchanges"]) == before:
        return None
    return json.dumps(data, indent=2, ensure_ascii=ensure_ascii) + "\n"


def main(argv: list[str]) -> int:
    check = "--check" in argv
    todo = []
    for name in sorted(set(DROP_STEPS) | READS_PAGE_BODY | set(NEW_ABOUT)):
        new = edited_scenario(name)
        if new != scenario_path(name).read_text(encoding="utf-8"):
            todo.append(("scenario", name, new, scenario_path(name)))
    for name in sorted(DROP_STEPS):
        if name in RERECORDED:
            continue
        new = edited_golden(name)
        if new is not None:
            todo.append(("golden", name, new, golden_path(name)))
    for name in DELETE:
        for path in (scenario_path(name), golden_path(name)):
            if path.exists():
                todo.append(("delete", name, None, path))
    for kind, name, text, path in todo:
        print(f"{'to do' if check else 'edit '} {kind:8} {name}")
        if not check:
            if text is None:
                subprocess.run(
                    ["git", "rm", "-q", "--", str(path)], cwd=ROOT, check=True
                )
            else:
                path.write_text(text, encoding="utf-8")
    if check and todo:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
