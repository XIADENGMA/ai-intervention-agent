"""Record vectors for the directory rules of the skill catalog.

`skill_catalog.py` turns the `skill_dirs` setting into directories (`resolve_skill_roots`),
walks them (`scan_roots`) and keeps the answer for a while (`get_catalog`). The replay in
`crates/ai-intervention-agent/tests/vectors_misc_skill_scan.rs` builds the same file trees in a
temp directory and calls the Rust copies.

A scenario is a tree and a list of calls. The tree is a list of steps, each a list:

- `["dir", path]`, `["file", path, text]`, `["bytes", path, hex]`, `["link", path, target]`,
  `["fifo", path]`, `["chmod", path, mode]` and `["remove", path]`. A text is a string or
  `[head, fill, count, tail]`, which is `head + fill * count + tail`.
- A path is relative to the tree. A link target is used as it is, so a relative target is read
  from the folder of the link. `{tree}` in a target stands for the tree.

A call is one of `resolve`, `scan`, `catalog`, `mutate` (more tree steps) and `invalidate`. The
clock of a call counts its reads: the first read gives `start`, the next `start + step`, and so
on. The answer of `scan` and `catalog` carries `reads`, the number of reads, because the Python
code reads the clock in a fixed order and a stop in the middle shows in the count.

The tree is always the folder `tree` inside a fresh temp directory, so that a label made from
the last two parts of a path does not depend on the temp name. A scenario that makes files
which only a user without special rights cannot read is marked `needs_permissions`. The replay
skips it when it runs as such a user.

The count of names read from one directory (4000) is left to a Rust test of its own: which
names a directory gives first depends on the file system.
"""

from __future__ import annotations

import os
import shutil
import sys
import tempfile
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import skill_catalog as sc  # noqa: E402


def skill(
    name: str | None = None, description: str | None = None, extra: str = ""
) -> str:
    lines = ["---"]
    if name is not None:
        lines.append(f"name: {name}")
    if description is not None:
        lines.append(f"description: {description}")
    if extra:
        lines.append(extra)
    lines.append("---")
    return "\n".join(lines) + "\nbody\n"


def text_of(spec: Any) -> str:
    if isinstance(spec, str):
        return spec
    head, fill, count, tail = spec
    return head + fill * count + tail


CHMODS: list[Path] = []


def fill(value: Any, tree: Path) -> Any:
    """`{tree}` replaced inside a setting, at any depth."""
    if isinstance(value, str):
        return value.replace("{tree}", str(tree))
    if isinstance(value, list):
        return [fill(item, tree) for item in value]
    return value


def apply(tree: Path, steps: list[list[Any]]) -> None:
    for step in steps:
        kind, rel = step[0], step[1]
        target = tree / rel
        if kind == "dir":
            target.mkdir(parents=True, exist_ok=True)
        elif kind in ("file", "bytes"):
            target.parent.mkdir(parents=True, exist_ok=True)
            if kind == "file":
                target.write_bytes(text_of(step[2]).encode("utf-8"))
            else:
                target.write_bytes(bytes.fromhex(step[2]))
        elif kind == "link":
            target.parent.mkdir(parents=True, exist_ok=True)
            os.symlink(step[2].replace("{tree}", str(tree)), target)
        elif kind == "fifo":
            target.parent.mkdir(parents=True, exist_ok=True)
            os.mkfifo(target)
        elif kind == "chmod":
            os.chmod(target, step[2])
            CHMODS.append(target)
        elif kind == "remove":
            if target.is_dir() and not target.is_symlink():
                shutil.rmtree(target)
            else:
                target.unlink()
        else:
            raise ValueError(kind)


class Clock:
    def __init__(self, start: float, step: float) -> None:
        self.start = start
        self.step = step
        self.reads = 0

    def __call__(self) -> float:
        value = self.start + self.step * self.reads
        self.reads += 1
        return value


def path_of(tree: Path, text: str | None) -> Path | None:
    return None if text is None else Path(text.replace("{tree}", str(tree)))


def show_catalog(catalog: sc.Catalog, clock: Clock) -> dict[str, Any]:
    return {
        "skills": [dict(entry) for entry in catalog["skills"]],
        "truncated": catalog["truncated"],
        "reads": clock.reads,
    }


def run_call(tree: Path, call: dict[str, Any]) -> None:
    op = call["op"]
    if op == "mutate":
        apply(tree, call["tree"])
    elif op == "invalidate":
        sc.invalidate_cache()
    elif op == "resolve":
        roots = sc.resolve_skill_roots(
            fill(call["configured"], tree),
            home=path_of(tree, call["home"]),
            cwd=path_of(tree, call["cwd"]),
        )
        call["out"] = [
            [str(root.path).replace(str(tree), "{tree}"), root.kind, root.label]
            for root in roots
        ]
    elif op == "scan":
        clock = Clock(call["clock"]["start"], call["clock"]["step"])
        roots = [
            sc.SkillRoot(Path(path.replace("{tree}", str(tree))), kind, label)
            for path, kind, label in call["roots"]
        ]
        catalog = sc.scan_roots(
            roots, limit=call["limit"], budget=call["budget"], clock=clock
        )
        call["out"] = show_catalog(catalog, clock)
    elif op == "catalog":
        clock = Clock(call["clock"]["start"], call["clock"]["step"])
        catalog = sc.get_catalog(
            fill(call["configured"], tree),
            home=path_of(tree, call["home"]),
            cwd=path_of(tree, call["cwd"]),
            ttl=call["ttl"],
            clock=clock,
        )
        call["out"] = show_catalog(catalog, clock)
    else:
        raise ValueError(op)


def record(scenario: dict[str, Any]) -> dict[str, Any]:
    base = Path(tempfile.mkdtemp(prefix="aiia-skills-"))
    tree = base / "tree"
    tree.mkdir()
    sc.invalidate_cache()
    try:
        apply(tree, scenario["tree"])
        for call in scenario["calls"]:
            run_call(tree, call)
    finally:
        for path in sorted(CHMODS, key=lambda item: len(item.parts)):
            if path.exists():
                path.chmod(0o755)
        CHMODS.clear()
        shutil.rmtree(base, ignore_errors=True)
    return scenario


def scan_call(
    roots: list[list[str]],
    *,
    limit: int = sc.MAX_ENTRIES,
    budget: float = sc.SCAN_BUDGET_SECONDS,
    start: float = 0.0,
    step: float = 0.0,
) -> dict[str, Any]:
    return {
        "op": "scan",
        "roots": roots,
        "limit": limit,
        "budget": budget,
        "clock": {"start": start, "step": step},
    }


def catalog_call(
    configured: Any,
    *,
    start: float,
    step: float = 0.0,
    ttl: float = sc.CACHE_TTL_SECONDS,
    home: str | None = "{tree}/home",
    cwd: str | None = "{tree}/work",
) -> dict[str, Any]:
    return {
        "op": "catalog",
        "configured": configured,
        "home": home,
        "cwd": cwd,
        "ttl": ttl,
        "clock": {"start": start, "step": step},
    }


def resolve_call(
    configured: Any, home: str | None = "{tree}/home", cwd: str | None = "{tree}/work"
) -> dict[str, Any]:
    return {"op": "resolve", "configured": configured, "home": home, "cwd": cwd}


SKILLS_ROOT = "{tree}/skills"
COMMANDS_ROOT = "{tree}/commands"


def walk_scenarios() -> list[dict[str, Any]]:
    skipped = [
        ".git",
        ".hg",
        ".svn",
        ".idea",
        ".vscode",
        ".venv",
        "venv",
        "node_modules",
        "__pycache__",
    ]
    tree: list[list[Any]] = [
        ["file", "skills/SKILL.md", skill("root-skill", "at the root")],
        ["file", "skills/alpha/SKILL.md", skill("alpha", "first")],
        ["file", "skills/alpha/nested/SKILL.md", "no front matter here\n"],
        [
            "file",
            "skills/alpha/nested/deep/SKILL.md",
            skill("deep", "below a skipped one"),
        ],
        ["file", "skills/beta/SKILL.md", skill("Beta Skill", "trigger name: bee")],
        ["file", "skills/beta/s1/s2/s3/SKILL.md", skill("level4", "depth four")],
        ["file", "skills/beta/s1/s2/s3/s4/SKILL.md", skill("level5", "depth five")],
        [
            "file",
            "skills/.hidden/SKILL.md",
            skill("hidden-dir", "dot folders are walked"),
        ],
        ["file", "skills/gamma/SKILL.md/SKILL.md", skill("inside", "never read")],
        [
            "file",
            "skills/delta/skill.md",
            skill("lower", "wrong case of the file name"),
        ],
        ["file", "skills/eps/SKILL.md", skill("off", "no", "user-invocable: false")],
        ["file", "skills/zeta/SKILL.md", ""],
        ["bytes", "skills/eta/SKILL.md", "fffe00ff2d2d2d0a"],
        [
            "file",
            "skills/theta/SKILL.md",
            "\ufeff---\r\nname: crlf\r\ndescription: with a mark\r\n---\r\nbody",
        ],
        ["file", "skills/iota/SKILL.md", "---\nwhen_to_use: use it later\n---\n"],
        ["file", "skills/kappa folder/SKILL.md", "---\ndescription: no name\n---\n"],
        ["file", "skills/lambda/SKILL.md", skill("same", "first of two")],
        ["file", "skills/mu/SKILL.md", skill("SAME", "second of two")],
        ["file", "skills/nu/SKILL.md", skill("a/b", "name with a slash")],
        ["file", "skills/xi/SKILL.md", skill("\u00dfx", "sharp s sorts as ss")],
        [
            "file",
            "skills/omicron/SKILL.md",
            skill("Zeta", "upper case sorts with lower"),
        ],
    ]
    for name in skipped:
        tree.append(["file", f"skills/{name}/SKILL.md", skill(f"in-{name}", "skipped")])
    tree.append(
        [
            "file",
            "skills/alpha/node_modules/x/SKILL.md",
            skill("deep-skipped", "skipped"),
        ]
    )
    return [
        {
            "name": "walk_basic",
            "tree": tree,
            "calls": [scan_call([[SKILLS_ROOT, "skill", "walk"]])],
        },
        {
            "name": "walk_limits",
            "tree": tree,
            "calls": [
                scan_call([[SKILLS_ROOT, "skill", "walk"]], limit=limit)
                for limit in (0, 1, 2, 5, 12, 100)
            ],
        },
    ]


def head_scenarios() -> list[dict[str, Any]]:
    # The head that is read is 16384 bytes. A `name:` line ends exactly at the limit, one byte
    # short of it, or one byte past it. In the last file the final letter of the name is the
    # first byte that the read leaves out.
    prefix = "---\ndescription: "
    line = "\nname: late\n"
    exact = 16384 - len(prefix.encode()) - len(line.encode())
    return [
        {
            "name": "head_limit",
            "tree": [
                ["file", "skills/exact/SKILL.md", [prefix, "x", exact, line + "---\n"]],
                [
                    "file",
                    "skills/short/SKILL.md",
                    [prefix, "x", exact - 1, line + "---\n"],
                ],
                [
                    "file",
                    "skills/over/SKILL.md",
                    [prefix, "x", exact + 1, line + "---\n"],
                ],
                [
                    "file",
                    "skills/straddle/SKILL.md",
                    [prefix, "x", exact + 2, line + "---\n"],
                ],
                [
                    "file",
                    "skills/multibyte/SKILL.md",
                    [prefix, "\u00e9", 8200, "\nname: lost\n---\n"],
                ],
                [
                    "file",
                    "skills/unclosed/SKILL.md",
                    ["---\nname: unclosed\ndescription: ", "word ", 5000, ""],
                ],
            ],
            "calls": [scan_call([[SKILLS_ROOT, "skill", "head"]])],
        }
    ]


def link_scenarios() -> list[dict[str, Any]]:
    tree: list[list[Any]] = [
        [
            "file",
            "skills/z_real/SKILL.md",
            "---\ndescription: no name, so the folder name\n---\n",
        ],
        ["file", "skills/z_real/inner/SKILL.md", skill(None, "inner folder")],
        ["link", "skills/a_link", "z_real"],
        ["link", "skills/z_real/loop", "../z_real"],
        ["link", "skills/up", ".."],
        ["link", "skills/file_skill/SKILL.md", "../z_real/SKILL.md"],
        ["link", "skills/dangling/SKILL.md", "nowhere"],
        ["link", "skills/dangling_dir", "nowhere"],
        ["file", "other/SKILL.md", skill(None, "outside the root")],
        ["link", "skills/to_outside", "{tree}/other"],
    ]
    commands: list[list[Any]] = [
        ["file", "commands/build.md", "# Build the project\n\nsteps\n"],
        ["file", "commands/Deploy.MD", "---\ndescription: Deploy it\n---\n"],
        ["file", "commands/.hidden.md", "# hidden\n"],
        ["file", "commands/notes.txt", "# not markdown\n"],
        ["file", "commands/sub/inner.md", "# nested\n"],
        ["dir", "commands/dir.md"],
        ["link", "commands/link.md", "build.md"],
        ["link", "commands/dangling.md", "nowhere.md"],
        ["fifo", "commands/fifo.md"],
        ["file", "commands/a.md.md", "# double\n"],
        ["file", "commands/.md", "# only an extension\n"],
        ["file", "commands/with space.md", "---\ndescription: spaced\n---\n"],
        ["file", "commands/UPPER.Md", "## Second level\n"],
        ["file", "commands/\u00fcn\u00ef.md", "#\u3000wide space heading\n"],
        ["file", "commands/empty.md", ""],
        ["file", "commands/hidden-skill.md", "---\nuser-invocable: no\n---\n"],
        ["file", "commands/skill-in-cmd/SKILL.md", skill("ignored", "not a command")],
        ["file", "commands/trigger.md", "---\ndescription: trigger name: do-it\n---\n"],
        ["file", "commands/long.md", ["# ", "L", 400, "\n"]],
    ]
    return [
        {
            "name": "walk_links",
            "tree": tree,
            "calls": [scan_call([[SKILLS_ROOT, "skill", "links"]])],
        },
        {
            "name": "commands_dir",
            "tree": commands,
            "calls": [
                scan_call([[COMMANDS_ROOT, "command", "cmds"]]),
                scan_call([[COMMANDS_ROOT, "skill", "as skills"]]),
            ],
        },
    ]


def permission_scenarios() -> list[dict[str, Any]]:
    return [
        {
            "name": "unreadable_files",
            "needs_permissions": True,
            "tree": [
                ["file", "skills/open/SKILL.md", skill("open", "readable")],
                ["file", "skills/closed/SKILL.md", skill("closed", "unreadable")],
                ["chmod", "skills/closed/SKILL.md", 0],
                [
                    "file",
                    "skills/locked/SKILL.md",
                    skill("locked", "in a locked folder"),
                ],
                [
                    "file",
                    "skills/locked/inner/SKILL.md",
                    skill("locked-inner", "below it"),
                ],
                ["chmod", "skills/locked", 0],
                [
                    "file",
                    "skills/listonly/SKILL.md",
                    skill("listonly", "read but not searched"),
                ],
                [
                    "file",
                    "skills/listonly/sub/SKILL.md",
                    skill("listonly-sub", "below it"),
                ],
                ["chmod", "skills/listonly", 0o444],
                ["file", "commands/ok.md", "# fine\n"],
                ["file", "commands/secret.md", "# secret\n"],
                ["chmod", "commands/secret.md", 0],
            ],
            "calls": [
                scan_call([[SKILLS_ROOT, "skill", "perm"]]),
                scan_call([[COMMANDS_ROOT, "command", "perm cmds"]]),
                scan_call([["{tree}/skills/locked", "skill", "locked root"]]),
            ],
        }
    ]


def deadline_scenarios() -> list[dict[str, Any]]:
    tree: list[list[Any]] = []
    for index, name in enumerate("abcdef"):
        tree.append(["file", f"one/{name}/SKILL.md", skill(f"one-{name}", "d")])
        if index % 2 == 0:
            tree.append(
                ["file", f"one/{name}/inner/SKILL.md", skill(f"one-{name}-in", "d")]
            )
        tree.append(["file", f"two/{name}/SKILL.md", skill(f"two-{name}", "d")])
    for name in ("p", "q", "r", "s"):
        tree.append(["file", f"cmds/{name}.md", f"# command {name}\n"])
    roots = [
        ["{tree}/one", "skill", "one"],
        ["{tree}/cmds", "command", "cmds"],
        ["{tree}/two", "skill", "two"],
    ]
    calls = []
    for budget in (0.0, 0.5, 1.0, 2.0, 3.0, 4.5, 6.0, 8.0, 12.0, 20.0, 40.0, 100.0):
        calls.append(scan_call(roots, budget=budget, start=0.0, step=1.0))
    for step in (0.25, 0.5, 2.0):
        calls.append(scan_call(roots, budget=3.0, start=10.0, step=step))
    for single in roots:
        for budget in (1.0, 2.0, 3.0, 5.0):
            calls.append(scan_call([single], budget=budget, start=0.0, step=1.0))
    calls.append(scan_call(roots, budget=3.0, start=0.0, step=-1.0))
    return [{"name": "deadline_sweep", "tree": tree, "calls": calls}]


def merge_scenarios() -> list[dict[str, Any]]:
    tree: list[list[Any]] = [
        ["file", "r1/a/SKILL.md", skill("Same", "from r1")],
        ["file", "r1/b/SKILL.md", skill("only-r1", "r1")],
        ["file", "r2/c/SKILL.md", skill("SAME", "from r2 (loses)")],
        ["file", "r2/d/SKILL.md", skill("only-r2", "r2")],
        ["file", "r2/e/SKILL.md", skill("Stra\u00dfe", "sharp s")],
        ["file", "r2/f/SKILL.md", skill("STRASSE", "loses to the one above")],
        ["file", "cmds/same.md", "# command with the same token\n"],
        ["file", "cmds/zzz.md", "# last command\n"],
    ]
    roots = [
        ["{tree}/r1", "skill", "r1"],
        ["{tree}/r2", "skill", "r2"],
        ["{tree}/cmds", "command", "cmds"],
    ]
    reordered = [roots[2], roots[0], roots[1]]
    calls = [
        scan_call(roots, limit=limit) for limit in (0, 1, 2, 3, 4, 5, 6, 7, 8, 100)
    ]
    calls += [scan_call(reordered, limit=limit) for limit in (0, 1, 3, 100)]
    return [{"name": "merge_and_limit", "tree": tree, "calls": calls}]


def resolve_scenarios() -> list[dict[str, Any]]:
    tree: list[list[Any]] = [
        ["dir", "home/.cursor/skills"],
        ["dir", "home/.cursor/skills-cursor"],
        ["dir", "home/.agents/skills"],
        ["dir", "home/.codex/prompts"],
        ["dir", "home/.claude/commands"],
        ["dir", "home/work/.cursor/skills"],
        ["dir", "home/work/.claude/commands"],
        ["dir", "home/work/docs/Commands"],
        ["dir", "home/work/docs/PROMPTS"],
        ["dir", "home/work/plain"],
        ["dir", "elsewhere/skills"],
        ["dir", "work/.cursor/skills"],
        ["dir", "work/.cursor/commands"],
        ["dir", "work/.codex/skills"],
        ["dir", "work/rel/skills"],
        ["dir", "work/Commands"],
        ["file", "work/file.txt", "not a directory"],
        ["link", "work/alias", "rel/skills"],
        ["link", "home/linked", "{tree}/elsewhere/skills"],
    ]
    configured = [
        ["auto"],
        ["AUTO", "auto", "Auto"],
        ["rel/skills", "./rel/skills", "rel/../rel/skills", "rel/skills/", "alias"],
        ["missing", "file.txt", "Commands", "{tree}/elsewhere/skills", "~/linked"],
        ["~", "~/.cursor/skills", "~\\x", "~nosuchuser_x/y"],
        ["~/work/docs/Commands", "~/work/docs/PROMPTS", "~/work/plain", "~/work"],
        ["auto", "rel/skills", "{tree}/elsewhere/skills"],
        ["rel/skills", "auto"],
        # The word is read in any case, at any place of the list.
        ["AUTO", "rel/skills"],
        ["rel/skills", "Auto"],
        [],
        None,
        "auto",
        [1, 2],
        ["", "  "],
        [".", "..", "./."],
    ]
    calls: list[dict[str, Any]] = []
    for entry in configured:
        calls.append(resolve_call(entry))
    # A working directory inside the home, equal to it, and a home without the directories.
    for home, cwd in (
        ("{tree}/home", "{tree}/home/work"),
        ("{tree}/home/work", "{tree}/home"),
        ("{tree}/home", "{tree}/home"),
        ("{tree}/elsewhere", "{tree}/work"),
        ("{tree}/home", "{tree}/home/work/docs"),
    ):
        calls.append(
            resolve_call(["auto", "docs", "~/work/docs/Commands", "plain"], home, cwd)
        )
    return [{"name": "resolve_roots", "tree": tree, "calls": calls}]


def cache_scenarios() -> list[dict[str, Any]]:
    tree: list[list[Any]] = [
        ["file", "home/skills/one/SKILL.md", skill("one", "first")],
        ["dir", "home/other"],
    ]
    one = ["~/skills"]
    two = ["~/skills", "~/other"]
    new_skill = ["file", "home/skills/two/SKILL.md", skill("two", "second")]
    # The stamp of a call is its last clock read, `start + step * (reads - 1)`. Each call that
    # follows starts relative to the stamp of the call that filled the cache.
    calls: list[dict[str, Any]] = [
        catalog_call(one, start=100.0),
        {"op": "mutate", "tree": [new_skill]},
        catalog_call(one, start=100.0),
        catalog_call(one, start=129.0),
        catalog_call(one, start=130.0),
        {
            "op": "mutate",
            "tree": [["file", "home/skills/three/SKILL.md", skill("three", "third")]],
        },
        catalog_call(one, start=159.0),
        catalog_call(one, start=160.0),
        catalog_call(one, start=10.0),
        catalog_call(one, start=10.0),
        {"op": "mutate", "tree": [["remove", "home/skills/three"]]},
        catalog_call(one, start=11.0),
        catalog_call(two, start=11.0),
        catalog_call(one, start=11.0),
        {"op": "invalidate"},
        catalog_call(one, start=11.0),
        catalog_call(one, start=11.0, ttl=0.0),
        catalog_call(one, start=11.0, ttl=0.5),
        catalog_call(one, start=11.0, ttl=1000.0),
        catalog_call(one, start=500.0, step=1.0, ttl=1000.0),
        catalog_call(one, start=900.0, step=1.0, ttl=1000.0),
        {
            "op": "mutate",
            "tree": [
                ["dir", "home/skills/four"],
                ["file", "home/skills/four/SKILL.md", skill("four", "fourth")],
            ],
        },
        catalog_call(one, start=1500.0, step=0.5, ttl=1000.0),
        catalog_call(one, start=1502.0, step=0.5, ttl=1000.0),
        {"op": "mutate", "tree": [["remove", "home/skills"]]},
        catalog_call(one, start=3000.0),
        catalog_call(two, start=3001.0),
    ]
    return [{"name": "cache_sequence", "tree": tree, "calls": calls}]


def main() -> None:
    scenarios: list[dict[str, Any]] = []
    for group in (
        walk_scenarios,
        head_scenarios,
        link_scenarios,
        permission_scenarios,
        deadline_scenarios,
        merge_scenarios,
        resolve_scenarios,
        cache_scenarios,
    ):
        scenarios.extend(record(scenario) for scenario in group())
    write_vectors("misc_skill_scan", {"scenarios": scenarios})


if __name__ == "__main__":
    main()
