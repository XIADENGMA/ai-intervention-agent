"""Record the inputs of `tests/test_skill_catalog_r721.py` as vectors.

The misc slice records `skill_catalog.py` with generated documents and trees. This recorder holds
the inputs of the Python test file itself, one for one, so that every case of that file has a lock
that names it. The outputs come from the real module.

Sets:

- `frontmatter`, `entries`, `tokens`: the same shapes as `misc_skill_text`. The documents are the
  parameters of the front matter test and the documents of the tests that read a meta; the tokens
  are the parameters of the slash token test and its bound; the entries are the calls of the row
  tests.
- `normalize_skill_dirs`: `[{"in", "out"}]` for the values of the setting test and a list over
  the cap.
- `config_model`: `[{"in", "out"}]`, the `skill_dirs` that `FeedbackSectionConfig` keeps for a
  raw section.
- `scenarios`: the same format as `misc_skill_scan`, one scenario for each test that builds a tree.
  The tree is `{tree}`. A test that puts the home and the working directory in two folders uses
  `{tree}/home` and `{tree}/project`.

Left to Rust tests: the hostile documents (too long to store), the 8 threads of the concurrency
test, the call with no injected home, and the scan that a monkeypatch makes fail.
"""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any, Literal

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import misc_skill_scan as scan  # noqa: E402
import misc_skill_text as text  # noqa: E402

from ai_intervention_agent import dir_settings as ds  # noqa: E402
from ai_intervention_agent import skill_catalog as sc  # noqa: E402
from ai_intervention_agent.shared_types import FeedbackSectionConfig  # noqa: E402

FRONTMATTER_DOCUMENTS = [
    "---\nname: plain\n---\n",
    '---\nname: "quoted: yes"\n---\n',
    "---\nname: 'it''s'\n---\n",
    '---\nname: "a \\"b\\" \\u00e9 \\x41"\n---\n',
    "---\nname: x # comment\n---\n",
    "---\nname: C#\n---\n",
    '---\nname: "x # kept"\n---\n',
    "---\nurl: http://a.b/c\n---\n",
    "---\ndescription: >\n  folded\n  text\n\n  more\n---\n",
    "---\ndescription: |-\n  literal\n  text\n---\n",
    "---\ndescription:\n  indented plain\n  scalar\n---\n",
    "---\ndescription: first\n  second\n---\n",
    '---\ndescription: "multi\n  line"\n---\n',
    "---\nname: a\nname: b\n---\n",
    "\ufeff---\nname: bom\n---\n",
    "---\r\nname: crlf\r\n---\r\n",
    "---\nname: dots\n...\nbody\n",
    "---\nname: unterminated\ndescription: still read",
    "---  \nname: padded fence\n---\n",
    # Nested structures never leak into the top level.
    "---\n"
    "name: outer\n"
    "metadata:\n"
    '  user-invocable: "false"\n'
    "  name: inner\n"
    "tags:\n"
    "  - a\n"
    "  - b\n"
    "flow: [a, b]\n"
    "map: {a: 1}\n"
    "description: kept\n"
    "---\n",
    # No fence: all body.
    "# Title\n\nname: not front matter\n",
    "",
    "--- not a fence\nname: x\n---\n",
    # The body follows the closing fence.
    "---\nname: x\n---\nline one\n---\nline two\n",
    # A localised skill.
    "---\n"
    'name: "CTF•Web 漏洞"\n'
    'description: "用于 XSS、SQL 注入、SSRF 等 Web 类 CTF 题;触发名:ctf-web"\n'
    "metadata:\n"
    '  user-invocable: "false"\n'
    "---\n",
]

# (name, description, fallback). The last two are the bound tests.
TOKENS = [
    ("ctf-web", "", "folder"),
    ("CTF•Web 漏洞", "用于 Web 题;触发名:ctf-web", "CTF•Web 漏洞"),
    ("CTF•Web 漏洞", "用于 Web 题;触发名：ctf-web", "x"),
    ("Display Name", "Trigger name: `my-skill`", "folder"),
    ("Display Name", "trigger name = Alpha_1.2", "folder"),
    ("MinerU Document Extractor", "", "mineru"),
    ("CTF•AI/ML 攻防", "", "ML 攻防"),
    ("A  B/C\\D", "", "also bad"),
    ("  ", "", "folder"),
    ("", "", ""),
    ("x\u0000y\u0007z w", "", "bad name"),
    ("short", "Trigger: when the user asks", "folder"),
    ("n", "trigger name:", "folder"),
    ("a b " * 100, "", ""),
    ("é" * 200, "", ""),
]

# (text, fallback, kind, source)
ENTRIES: list[tuple[str, str, Literal["skill", "command"], str]] = [
    (
        '---\nname: review\ndescription: "Review a diff"\n---\nbody\n',
        "review-dir",
        "skill",
        "~/.cursor/skills",
    ),
    ("# no front matter\n", "x", "skill", "s"),
    ("---\nuser-invocable: false\nname: x\n---\n", "x", "skill", "s"),
    ('---\nuser-invocable: "False"\nname: x\n---\n', "x", "skill", "s"),
    ("---\nname: x\nuser-invocable: true\n---\n", "x", "skill", "s"),
    ("---\nname: x\ndisable-model-invocation: true\n---\n", "x", "skill", "s"),
    ("---\nname: x\nmetadata:\n  user-invocable: false\n---\n", "x", "skill", "s"),
    ("---\nname: x\nwhen_to_use: When asked\n---\n", "x", "skill", "s"),
    ("# Heading line\n\nMore text\n", "deploy", "command", "s"),
    ("---\nname: x\ndescription: " + "word " * 200 + "\n---\n", "x", "skill", "s"),
    ("---\nname: " + "n" * 200 + "\n---\n", "x", "skill", "s"),
]

DIR_SETTINGS: list[Any] = [
    None,
    "~/skills",
    ["auto", " ~/a ", ""],
    [],
    [1, None, {}],
    [" ", ""],
    5,
    {"a": 1},
    ("a", "b"),
    ["a\x00b", "ok"],
    ["x" * (ds.MAX_PATH_LENGTH + 1), "ok"],
    [f"d{i}" for i in range(100)],
]

RAW_SECTIONS: list[dict[str, Any]] = [
    {},
    {"skill_dirs": []},
    {"skill_dirs": "~/x"},
    {"skill_dirs": [3]},
    {"skill_dirs": None},
    {"skill_dirs": ["auto", "~/team"]},
]


def entry_rows() -> list[list[Any]]:
    rows = []
    for source_text, fallback, kind, source in ENTRIES:
        entry = sc.build_entry(source_text, fallback, kind, source)
        shown = (
            None
            if entry is None
            else {key: text.scrub(str(value)) for key, value in entry.items()}
        )
        rows.append([source_text, fallback, kind, source, shown])
    return rows


def token_rows() -> list[list[str]]:
    return [[*row, sc.slash_token(*row)] for row in TOKENS]


def front(lines: str, body: str = "Body\n") -> str:
    return f"---\n{lines}\n---\n{body}"


def skill_at(folder: str, lines: str, body: str = "Body\n") -> list[Any]:
    return ["file", f"{folder}/SKILL.md", front(lines, body)]


SKILLS = "{tree}/skills"
HOME = "{tree}/home"
PROJECT = "{tree}/project"


def scenario(
    name: str, tree: list[list[Any]], *calls: dict[str, Any], **extra: Any
) -> dict[str, Any]:
    return {"name": name, "tree": tree, "calls": list(calls), **extra}


def resolve_scenarios() -> list[dict[str, Any]]:
    resolve = scan.resolve_call
    return [
        scenario(
            "auto_order",
            [
                *[
                    ["dir", f"project/{path}"]
                    for path in (".cursor/skills", ".agents/skills", ".claude/commands")
                ],
                *[
                    ["dir", f"home/{path}"]
                    for path in (
                        ".cursor/skills",
                        ".cursor/skills-cursor",
                        ".claude/skills",
                        ".codex/skills",
                        ".codex/prompts",
                    )
                ],
            ],
            resolve(["auto"], HOME, PROJECT),
        ),
        scenario(
            "missing_and_files",
            [["dir", "home"], ["file", "project/afile", "x"]],
            resolve(["auto", "afile", "nope", "~/missing"], HOME, PROJECT),
        ),
        scenario(
            "cwd_is_home",
            [["dir", "home/.cursor/skills"]],
            resolve(["auto"], HOME, HOME),
        ),
        scenario(
            "explicit_entries",
            [
                ["dir", "home/mine"],
                ["dir", "project/team/skills"],
                ["dir", "elsewhere/deep/skills"],
            ],
            resolve(
                ["~/mine", "team/skills", "{tree}/elsewhere/deep/skills"],
                HOME,
                PROJECT,
            ),
        ),
        scenario(
            "roles",
            [["dir", f"project/{name}"] for name in ("commands", "Prompts", "skills")]
            + [["dir", "home"], ["dir", "project/anything"]],
            resolve(["commands", "Prompts", "skills", "anything"], HOME, PROJECT),
        ),
        scenario(
            "auto_case",
            [["dir", "home/.cursor/skills"], ["dir", "project"]],
            resolve(["AUTO", "auto", " Auto "], HOME, PROJECT),
        ),
        scenario(
            "spellings",
            [["dir", "home/.cursor/skills"], ["dir", "project"]],
            resolve(
                [
                    "auto",
                    "{tree}/home/.cursor/skills",
                    "{tree}/home/.cursor/skills/",
                    "{tree}/home/.cursor/../.cursor/skills",
                ],
                HOME,
                PROJECT,
            ),
        ),
        scenario(
            "empty_list",
            [["dir", "home/.cursor/skills"], ["dir", "project"]],
            resolve([], HOME, PROJECT),
            scan.catalog_call([], start=0.0, home=HOME, cwd=PROJECT),
        ),
    ]


def one_root(path: str = SKILLS, kind: str = "skill", label: str = "~/skills") -> Any:
    return [[path, kind, label]]


def scan_scenarios() -> list[dict[str, Any]]:
    call = scan.scan_call
    junk = [
        skill_at("skills/alpha", "name: alpha\ndescription: A"),
        skill_at("skills/group/inner", "name: inner\ndescription: I"),
        skill_at("skills/.system/imagegen", "name: imagegen\ndescription: G"),
        skill_at("skills/node_modules/pkg", "name: junk-a\ndescription: x"),
        skill_at("skills/.git/hooks", "name: junk-b\ndescription: x"),
        skill_at(
            "skills/alpha/references/deep", "name: reference-skill\ndescription: R"
        ),
        skill_at("skills/l1/l2/l3/l4/l5/l6", "name: too-deep\ndescription: x"),
        ["file", "skills/README.md", "# not a skill"],
        ["file", "skills/loose/notes.md", "# nothing"],
    ]
    commands = [
        ["file", "commands/deploy.md", "---\ndescription: Ship it\n---\nbody\n"],
        ["file", "commands/plain.md", "# Plain command\nbody\n"],
        ["file", "commands/UPPER.MD", "# Upper\n"],
        ["file", "commands/.hidden.md", "# Hidden\n"],
        ["file", "commands/notes.txt", "ignored"],
        ["file", "commands/nested/inner.md", "# Nested\n"],
        ["dir", "commands/folder.md"],
    ]
    head = b"---\nname: bytes\ndescription: caf\xe9 ok\n---\n" + b"\xff" * 100
    big_head = "---\nname: big\ndescription: early\n" + "x: "
    return [
        scenario("nested_and_hidden", junk, call(one_root())),
        scenario(
            "no_front_matter_and_hidden",
            [
                ["file", "skills/bare/SKILL.md", "# SKILL: no front matter\n"],
                skill_at("skills/hidden", "name: hidden\nuser-invocable: false"),
                skill_at("skills/shown", "name: shown"),
            ],
            call(one_root(label="s")),
        ),
        scenario(
            "command_directory",
            commands,
            call(one_root("{tree}/commands", "command", "./commands")),
        ),
        scenario(
            "duplicate_tokens",
            [
                skill_at("a/x", "name: Review\ndescription: from first"),
                skill_at("b/x", "name: review\ndescription: from second"),
                skill_at("b/y", "name: only-second\ndescription: kept"),
            ],
            call([["{tree}/a", "skill", "first"], ["{tree}/b", "skill", "second"]]),
        ),
        scenario(
            "sorted_by_token",
            [
                skill_at(f"skills/{name.lower()}", f"name: {name}")
                for name in ("Zeta", "alpha", "Beta", "gamma")
            ],
            call(one_root(label="s")),
        ),
        scenario(
            "entry_limit",
            [skill_at(f"skills/s{index}", f"name: s{index}") for index in range(5)],
            call(one_root(label="s"), limit=5),
            call(one_root(label="s"), limit=3),
        ),
        scenario(
            "time_budget",
            [
                skill_at(f"skills/s{index:02d}", f"name: s{index:02d}")
                for index in range(30)
            ],
            call(one_root(label="s"), budget=5.0, start=0.0, step=1.0),
        ),
        scenario(
            "symlinks",
            [
                skill_at("skills/real", "name: real"),
                skill_at("elsewhere/linked-skill", "name: linked"),
                ["link", "skills/linked", "{tree}/elsewhere/linked-skill"],
                ["link", "skills/real/loop", "{tree}/skills"],
                ["link", "skills/dangling", "{tree}/does-not-exist"],
            ],
            call(one_root(label="s")),
        ),
        scenario(
            "unreadable_and_not_regular",
            [
                skill_at("skills/ok", "name: ok"),
                skill_at("skills/locked", "name: locked"),
                ["chmod", "skills/locked/SKILL.md", 0],
                ["fifo", "skills/fifo/SKILL.md"],
            ],
            call(one_root(label="s")),
            needs_permissions=True,
        ),
        scenario(
            "bad_utf8_and_big_head",
            [
                ["bytes", "skills/bytes/SKILL.md", head.hex()],
                [
                    "file",
                    "skills/big/SKILL.md",
                    [big_head, "y", 100_000, "\n---\n"],
                ],
            ],
            call(one_root(label="s")),
        ),
        scenario(
            "no_paths_or_bodies",
            [
                skill_at(
                    "skills/secret",
                    "name: secret\ndescription: public text",
                    "TOP-SECRET-BODY\n",
                )
            ],
            call(one_root()),
        ),
        scenario(
            "cap_before_sort",
            [
                *[skill_at(f"a/a{index}", f"name: a{index}") for index in range(3)],
                *[skill_at(f"b/b{index}", f"name: b{index}") for index in range(3)],
            ],
            call([["{tree}/a", "skill", "a"], ["{tree}/b", "skill", "b"]], limit=4),
        ),
    ]


def cache_scenarios() -> list[dict[str, Any]]:
    catalog = scan.catalog_call
    one = ["auto"]
    return [
        scenario(
            "ttl_and_rebuild",
            [skill_at("home/.cursor/skills/one", "name: one"), ["dir", "project"]],
            catalog(one, start=100.0, home=HOME, cwd=PROJECT),
            {
                "op": "mutate",
                "tree": [skill_at("home/.cursor/skills/two", "name: two")],
            },
            catalog(one, start=100.0, home=HOME, cwd=PROJECT),
            catalog(one, start=131.0, home=HOME, cwd=PROJECT),
            {"op": "mutate", "tree": [skill_at("home/other/three", "name: three")]},
            catalog(["{tree}/home/other"], start=131.0, home=HOME, cwd=PROJECT),
            {"op": "invalidate"},
            {
                "op": "mutate",
                "tree": [skill_at("home/.cursor/skills/four", "name: four")],
            },
            catalog(one, start=131.0, home=HOME, cwd=PROJECT),
        ),
        scenario(
            "clock_goes_back",
            [skill_at("home/.cursor/skills/one", "name: one"), ["dir", "project"]],
            catalog(one, start=500.0, home=HOME, cwd=PROJECT),
            {
                "op": "mutate",
                "tree": [skill_at("home/.cursor/skills/two", "name: two")],
            },
            catalog(one, start=10.0, home=HOME, cwd=PROJECT),
        ),
    ]


def main() -> None:
    texts = FRONTMATTER_DOCUMENTS
    scenarios = [
        scan.record(item)
        for group in (resolve_scenarios, scan_scenarios, cache_scenarios)
        for item in group()
    ]
    data = {
        "frontmatter": text.frontmatter_set(texts),
        "entries": entry_rows(),
        "tokens": token_rows(),
        "normalize_skill_dirs": [
            {"in": value, "out": sc.normalize_skill_dirs(value)}
            for value in DIR_SETTINGS
        ],
        "config_model": [
            {"in": raw, "out": FeedbackSectionConfig.model_validate(raw).skill_dirs}
            for raw in RAW_SECTIONS
        ],
        "scenarios": scenarios,
    }
    write_vectors("routes_skill_catalog", data)


if __name__ == "__main__":
    main()
