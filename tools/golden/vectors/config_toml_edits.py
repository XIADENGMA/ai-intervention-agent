"""Record vectors for edits that change the shape of a TOML file.

Covers `_save_toml_with_comments` of `config_modules/toml_engine.py` where the file keeps its
comments and blank lines and an edit moves an item. The case that matters most is an array of
tables that becomes an empty array, which the reset of the feedback settings does: tomlkit
writes the new key above the blank line that ends the section, below the comments that stand
in front of the old tables. The other families put the same edit in every layout around it: no
gap, blank lines, comments, a table after, an array of tables after, the end of the file.

A recorder run is deterministic. The cases come from a fixed grid, not from a random draw.
"""

from __future__ import annotations

import copy
import logging
import math
import sys
from itertools import product
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))

from _util import REPO, isolate_config, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

import tomlkit  # noqa: E402

from ai_intervention_agent import config_manager as cm  # noqa: E402
from ai_intervention_agent.config_modules import toml_engine as te  # noqa: E402

# What stands between the last key of the section and the first table or array of tables.
GAPS = {
    "none": "",
    "blank": "\n",
    "two_blanks": "\n\n",
    "spaces": "  \n",
    "comment": "# about rows\n",
    "blank_comment": "\n# about rows\n",
    "comment_blank": "# about rows\n\n",
    "comments_around_blank": "# one\n\n# two\n",
}

# What stands between two tables of the array.
BETWEEN = {"none": "", "blank": "\n", "comment": "# between\n"}

# What follows the last table of the array, up to the end of the file.
TAILS = {
    "eof": "",
    "blank_eof": "\n",
    "comment_eof": "# end\n",
    "blank_comment_eof": "\n# end\n",
    "next_table": "[b]\nz = 1\n",
    "blank_next_table": "\n[b]\nz = 1\n",
    "banner_next_table": "# banner\n[b]\nz = 1\n",
    "blank_banner_next_table": "\n# banner\n[b]\nz = 1\n",
    "two_blanks_next_table": "\n\n[b]\nz = 1\n",
    "blank_next_array": "\n[[other]]\nq = 1\n",
    "blank_sub_table": "\n[a.sub]\ns = 1\n",
}

ROOT_TAILS = {
    "eof": "",
    "blank_eof": "\n",
    "comment_eof": "# end\n",
    "next_table": "[other]\nq = 1\n",
    "blank_next_table": "\n[other]\nq = 1\n",
    "banner_next_table": "\n# banner\n[other]\nq = 1\n",
    "blank_next_array": "\n[[more]]\nq = 1\n",
}


def plain(value: Any) -> Any:
    if isinstance(value, dict):
        return {k: plain(v) for k, v in value.items()}
    if isinstance(value, list):
        return [plain(v) for v in value]
    if isinstance(value, float) and not math.isfinite(value):
        raise TypeError("not a JSON number")
    if isinstance(value, bool | int | float | str):
        return value
    raise TypeError(f"not plain data: {type(value)}")


def manager(original: str | None) -> Any:
    m = cm.ConfigManager.__new__(cm.ConfigManager)
    m._original_content = original
    return m


def outcome(call: Any) -> dict[str, Any]:
    try:
        return {"ok": call()}
    except Exception:
        return {"error": True}


def flawed(original: str, updates: dict[str, Any], out: dict[str, Any]) -> bool:
    """Did tomlkit write a file that means something else than the file with the updates in it?"""
    text = out.get("ok")
    if not isinstance(text, str):
        return False
    try:
        before = cm.ConfigManager._parse_toml(original)
        after = cm.ConfigManager._parse_toml(text)
    except Exception:
        return True
    expected = te._merged_toml_data(before, updates)
    return not te._same_toml_data(after, expected)


def save_case(name: str, original: str, config: dict[str, Any]) -> dict[str, Any]:
    def run() -> Any:
        return manager(original)._save_toml_with_comments(copy.deepcopy(config))

    case: dict[str, Any] = {
        "name": name,
        "in": {"original": original, "config": config},
        "out": outcome(run),
    }
    updates = {k: v for k, v in config.items() if k != "network_security"}
    if flawed(original, updates, case["out"]):
        case["flaw"] = True
    return case


def parsed(original: str) -> dict[str, Any]:
    return plain(cm.ConfigManager._parse_toml(original))


def section_document(
    head: str,
    gap: str,
    form: str,
    between: str,
    tail: str,
    note: str = "",
) -> str:
    """A section `[a]` with one key, then the rows in the form asked for, then the tail."""
    text = f"{head}[a]\nk = 1{note}\n{gap}"
    if form == "inline":
        text += "rows = []\n"
    elif form == "aot1":
        text += "[[a.rows]]\nn = 1\n"
    elif form == "aot2":
        text += f"[[a.rows]]\nn = 1\n{between}[[a.rows]]\nn = 2 # two\nm = 'x'\n"
    else:
        raise ValueError(form)
    return text + tail


def section_edits(
    form: str, config: dict[str, Any]
) -> list[tuple[str, dict[str, Any]]]:
    """The edits of the config that one document gets, as full configs."""
    edits: list[tuple[str, dict[str, Any]]] = []

    def edit(name: str, change: Any) -> None:
        out = copy.deepcopy(config)
        change(out)
        edits.append((name, out))

    if form == "inline":
        edit("rows_to_aot", lambda c: c["a"].__setitem__("rows", [{"n": 5}]))
        edit(
            "rows_to_aot_and_new_key",
            lambda c: c["a"].update({"rows": [{"n": 5}, {"n": 6}], "new": 7}),
        )
        edit("rows_to_list", lambda c: c["a"].__setitem__("rows", [1, 2]))
        edit("new_key", lambda c: c["a"].__setitem__("new", 7))
        return edits
    edit("rows_to_empty", lambda c: c["a"].__setitem__("rows", []))
    edit(
        "rows_to_empty_and_new_key",
        lambda c: c["a"].update({"rows": [], "new": 7}),
    )
    # The dict order decides which edit comes first, so the new key is put in front of the rows.
    edit(
        "new_key_then_rows_to_empty",
        lambda c: c.__setitem__(
            "a",
            {
                "k": c["a"]["k"],
                "new": 7,
                "rows": [],
                **{
                    key: value
                    for key, value in c["a"].items()
                    if key not in ("k", "rows")
                },
            },
        ),
    )
    edit("new_key", lambda c: c["a"].__setitem__("new", 7))
    edit("rows_changed", lambda c: c["a"].__setitem__("rows", [{"n": 9}]))
    edit("rows_to_scalar", lambda c: c["a"].__setitem__("rows", 5))
    # A table over an array of tables takes the empty trail of the array, so tomlkit writes its
    # header without a line break.
    edit("rows_to_empty_table", lambda c: c["a"].__setitem__("rows", {}))
    edit("rows_to_table", lambda c: c["a"].__setitem__("rows", {"p": 1}))
    edit("rows_to_super_table", lambda c: c["a"].__setitem__("rows", {"x": {"p": 1}}))
    edit(
        "rows_to_empty_and_next_table",
        lambda c: (
            c["a"].__setitem__("rows", []),
            c.setdefault("b", {}).update({"z": 2}),
        ),
    )
    return edits


def section_cases() -> list[dict[str, Any]]:
    cases = []
    for (gap_name, gap), (form, between_name), tail_name in product(
        GAPS.items(),
        [
            ("inline", "none"),
            ("aot1", "none"),
            ("aot2", "none"),
            ("aot2", "blank"),
            ("aot2", "comment"),
        ],
        TAILS,
    ):
        between = BETWEEN[between_name]
        original = section_document("", gap, form, between, TAILS[tail_name])
        config = parsed(original)
        for edit_name, edited in section_edits(form, config):
            name = f"section {form}/{between_name} gap={gap_name} tail={tail_name} {edit_name}"
            cases.append(save_case(name, original, edited))
    # A note after a key, a head comment and a file without the final line break.
    for form, edit_name in (
        ("aot1", "rows_to_empty"),
        ("aot2", "rows_to_empty_and_new_key"),
    ):
        for head, note, tail_name in product(
            ["", "# my notes\n\n"], ["", "  # why"], ["eof", "blank_next_table"]
        ):
            original = section_document(head, "\n", form, "", TAILS[tail_name], note)
            for name, edited in section_edits(form, parsed(original)):
                if name == edit_name:
                    cases.append(
                        save_case(
                            f"section-notes {form} head={bool(head)} note={bool(note)} {tail_name} {name}",
                            original,
                            edited,
                        )
                    )
    for form in ("aot1", "aot2", "inline"):
        original = section_document("", "\n", form, "", "")
        original = original.rstrip("\n")
        for name, edited in section_edits(form, parsed(original)):
            cases.append(
                save_case(f"section-unfinished {form} {name}", original, edited)
            )
    return cases


def root_document(head: str, gap: str, count: int, tail: str) -> str:
    text = f"{head}[feedback]\nk = 1\n{gap}"
    for index in range(count):
        text += f"[[tools]]\nname = 'x{index}'\n"
        if index + 1 < count:
            text += "\n"
    return text + tail


def root_cases() -> list[dict[str, Any]]:
    cases = []
    for (head_name, head), (gap_name, gap), count, tail_name in product(
        [("none", ""), ("comment", "# top\n")],
        [
            ("none", ""),
            ("blank", "\n"),
            ("comment", "# the tools\n"),
            ("blank_comment", "\n# the tools\n"),
        ],
        [1, 2],
        ROOT_TAILS,
    ):
        original = root_document(head, gap, count, ROOT_TAILS[tail_name])
        config = parsed(original)
        for edit_name, change in (
            ("tools_to_empty", lambda c: c.__setitem__("tools", [])),
            (
                "tools_to_empty_and_new_key",
                lambda c: c.update({"tools": [], "extra": 1}),
            ),
            ("tools_changed", lambda c: c.__setitem__("tools", [{"name": "y"}])),
            ("tools_to_empty_table", lambda c: c.__setitem__("tools", {})),
            ("tools_to_table", lambda c: c.__setitem__("tools", {"name": "z"})),
            ("new_key", lambda c: c.__setitem__("extra", 1)),
        ):
            edited = copy.deepcopy(config)
            change(edited)
            name = f"root head={head_name} gap={gap_name} n={count} tail={tail_name} {edit_name}"
            cases.append(save_case(name, original, edited))
    for tail_name in ROOT_TAILS:
        original = (
            "[[tools]]\nname = 'x'\n\n[[tools]]\nname = 'y'\n" + ROOT_TAILS[tail_name]
        )
        config = parsed(original)
        for edit_name, change in (
            ("tools_to_empty", lambda c: c.__setitem__("tools", [])),
            (
                "tools_to_empty_and_new_key",
                lambda c: c.update({"tools": [], "extra": 1}),
            ),
        ):
            edited = copy.deepcopy(config)
            change(edited)
            cases.append(
                save_case(
                    f"root-first n=2 tail={tail_name} {edit_name}", original, edited
                )
            )
    return cases


def table_cases() -> list[dict[str, Any]]:
    """A table under a section that becomes a value, and the other way around."""
    cases = []
    for (gap_name, gap), tail_name in product(GAPS.items(), TAILS):
        original = f"[a]\nk = 1\n{gap}[a.sub]\ns = 1\n{TAILS[tail_name]}"
        try:
            config = parsed(original)
        except Exception:
            continue
        for edit_name, change in (
            ("sub_to_empty_list", lambda c: c["a"].__setitem__("sub", [])),
            ("sub_to_scalar", lambda c: c["a"].__setitem__("sub", 5)),
            (
                "sub_to_empty_and_new_key",
                lambda c: c["a"].update({"sub": [], "new": 7}),
            ),
            ("sub_to_array_of_tables", lambda c: c["a"].__setitem__("sub", [{"s": 2}])),
        ):
            edited = copy.deepcopy(config)
            change(edited)
            name = f"table gap={gap_name} tail={tail_name} {edit_name}"
            cases.append(save_case(name, original, edited))
    return cases


ARRAY_FORMS = {
    "empty": "items = []\n",
    "empty_note": "items = []  # none yet\n",
    "one_line": 'items = ["a", "b"]\n',
    "one_line_note": 'items = ["a", "b"] # two\n',
    "multi_line": 'items = [\n    "a",  # first\n    "b",\n]\n',
    "multi_line_one": 'items = [\n    "a",\n]\n',
}


def array_cases() -> list[dict[str, Any]]:
    """An array that changes length, and the comments around it."""
    cases = []
    for (form_name, form), (gap_name, gap), tail_name in product(
        ARRAY_FORMS.items(),
        [("none", ""), ("blank", "\n"), ("comment", "# before\n")],
        ["eof", "blank_eof", "next_table", "blank_banner_next_table"],
    ):
        original = f"[a]\nk = 1\n{gap}{form}z = 3\n{TAILS[tail_name]}"
        config = parsed(original)
        for edit_name, new in (
            ("to_empty", []),
            ("to_one", ["c"]),
            ("to_three", ["x", "y", "z"]),
            ("to_nested", [[1, 2], [3]]),
            ("to_tables", [{"p": 1}, {"p": 2}]),
        ):
            edited = copy.deepcopy(config)
            edited["a"]["items"] = new
            name = f"array {form_name} gap={gap_name} tail={tail_name} {edit_name}"
            cases.append(save_case(name, original, edited))
    return cases


def shape_cases() -> list[dict[str, Any]]:
    """Layouts of the section around the array of tables: a table before it, two arrays, an
    indent, and tables inside the array. Line ends of Windows are not here: the text mode of
    both programs turns them into plain ones before the engine sees the text."""
    cases = []
    layouts = {
        "table_before": "[a]\nk = 1\n[a.first]\nq = 1\n{gap}[[a.rows]]\nn = 1\n{tail}",
        "table_before_blank": "[a]\nk = 1\n\n[a.first]\nq = 1\n{gap}[[a.rows]]\nn = 1\n{tail}",
        "two_arrays": "[a]\nk = 1\n{gap}[[a.rows]]\nn = 1\n\n[[a.more]]\nm = 1\n{tail}",
        "sub_in_array": "[a]\nk = 1\n{gap}[[a.rows]]\nn = 1\n[a.rows.sub]\nq = 1\n{tail}",
        "indented": "  [a]\n  k = 1\n{gap}  [[a.rows]]\n  n = 1\n{tail}",
        "indented_tail": "  [a]\n  k = 1\n{gap}  [[a.rows]]\n  n = 1\n{tail}  [b]\n  z = 1\n",
    }
    gaps = {
        "none": "",
        "blank": "\n",
        "comment": "# about rows\n",
        "blank_comment": "\n# about rows\n",
    }
    tails = {
        "eof": "",
        "blank_eof": "\n",
        "next_table": "[b]\nz = 1\n",
        "blank_banner_next_table": "\n# banner\n[b]\nz = 1\n",
    }
    for layout_name, layout in layouts.items():
        for (gap_name, gap), (tail_name, tail) in product(gaps.items(), tails.items()):
            if layout_name == "indented_tail" and tail_name != "eof":
                continue
            original = layout.format(gap=gap, tail=tail)
            try:
                config = parsed(original)
            except Exception:
                continue
            edits: list[tuple[str, Any]] = [
                ("rows_to_empty", lambda c: c["a"].__setitem__("rows", [])),
                (
                    "rows_to_empty_and_new_key",
                    lambda c: c["a"].update({"rows": [], "new": 7}),
                ),
                ("rows_to_scalar", lambda c: c["a"].__setitem__("rows", 5)),
                ("rows_to_empty_table", lambda c: c["a"].__setitem__("rows", {})),
                ("new_key", lambda c: c["a"].__setitem__("new", 7)),
            ]
            if layout_name == "two_arrays":
                edits.append(
                    (
                        "both_to_empty",
                        lambda c: c["a"].update({"rows": [], "more": []}),
                    )
                )
            for edit_name, change in edits:
                edited = copy.deepcopy(config)
                change(edited)
                name = (
                    f"shape {layout_name} gap={gap_name} tail={tail_name} {edit_name}"
                )
                cases.append(save_case(name, original, edited))
    return cases


def table_over_value_cases() -> list[dict[str, Any]]:
    """Plain values that become tables. A table that replaces a value goes in front of the first
    table of the section, so the second one goes in front of the first."""
    cases = []
    heads = {
        "plain": "[a]\nx = 1\ny = 2\nz = 3\n",
        "comments": "[a]\n# the x\nx = 1\n\n# the y\ny = 2\nz = 3\n# after\n",
        "table_after": "[a]\nx = 1\ny = 2\nz = 3\n\n[a.sub]\ns = 1\n",
        "banner_after": "[a]\nx = 1\ny = 2\nz = 3\n\n# banner\n[b]\nq = 1\n",
        "array_after": "[a]\nx = 1\ny = 2\nz = 3\n\n[[a.rows]]\nn = 1\n",
    }
    changes = {
        "x": {"x": {"p": 1}},
        "y": {"y": {"p": 1}},
        "xy": {"x": {"p": 1}, "y": {"q": 2}},
        "yx": {"y": {"q": 2}, "x": {"p": 1}},
        "xyz": {"x": {"p": 1}, "y": {"q": 2}, "z": {"r": 3}},
        "x_rows": {"x": [{"p": 1}]},
        "xy_rows": {"x": [{"p": 1}], "y": [{"q": 2}, {"q": 3}]},
        "x_table_y_rows": {"x": {"p": 1}, "y": [{"q": 2}]},
        "x_empty_table": {"x": {}},
        "x_list": {"x": [1, 2]},
        "whole": {"x": {"p": 1}, "y": 9, "z": [1]},
    }
    for (head_name, head), (change_name, change) in product(
        heads.items(), changes.items()
    ):
        config = parsed(head)
        edited = copy.deepcopy(config)
        edited["a"].update(copy.deepcopy(change))
        name = f"value-to-table {head_name} {change_name}"
        cases.append(save_case(name, head, edited))
    return cases


def hidden_cases() -> list[dict[str, Any]]:
    """Tables whose parent has no header of its own, such as `[custom.b]` alone. The page writes
    them for a section that a user made up. An edit that turns the child into a value gives the
    parent a header, and the blank lines around it have to come out as tomlkit has them."""
    layouts = {
        "alone": ("[custom.b]\nc = 240\n", ("custom", "b")),
        "blank_end": ("[custom.b]\nc = 240\n\n", ("custom", "b")),
        "comment_end": ("[custom.b]\nc = 240\n# end\n", ("custom", "b")),
        "blank_before": ("\n[custom.b]\nc = 240\n", ("custom", "b")),
        "two_blank_before": ("\n\n[custom.b]\nc = 240\n", ("custom", "b")),
        "comment_before": ("# about custom\n[custom.b]\nc = 240\n", ("custom", "b")),
        "comment_blank_before": (
            "# about custom\n\n[custom.b]\nc = 240\n",
            ("custom", "b"),
        ),
        "blank_comment_before": (
            "\n# about custom\n[custom.b]\nc = 240\n",
            ("custom", "b"),
        ),
        "tight_root": ("top = 1\n[custom.b]\nc = 240\n", ("custom", "b")),
        "tight_table": ("[other]\nz = 1\n[custom.b]\nc = 240\n", ("custom", "b")),
        "root_comment": (
            "top = 1\n# about custom\n[custom.b]\nc = 240\n",
            ("custom", "b"),
        ),
        "root_blank_comment": (
            "top = 1\n\n# about custom\n[custom.b]\nc = 240\n",
            ("custom", "b"),
        ),
        "table_comment": (
            "[other]\nz = 1\n\n# about custom\n[custom.b]\nc = 240\n",
            ("custom", "b"),
        ),
        "root_before": ("top = 1\n\n[custom.b]\nc = 240\n", ("custom", "b")),
        "two_children": (
            "[custom.b]\nc = 240\n\n[custom.d]\ne = 1\n",
            ("custom", "b"),
        ),
        "second_child": (
            "[custom.b]\nc = 240\n\n[custom.d]\ne = 1\n",
            ("custom", "d"),
        ),
        "table_after": ("[custom.b]\nc = 240\n\n[other]\nz = 1\n", ("custom", "b")),
        "table_before": ("[other]\nz = 1\n\n[custom.b]\nc = 240\n", ("custom", "b")),
        "banner_after": (
            "[custom.b]\nc = 240\n\n# banner\n[other]\nz = 1\n",
            ("custom", "b"),
        ),
        "array_after": ("[custom.b]\nc = 240\n\n[[more]]\nq = 1\n", ("custom", "b")),
        "deep": ("[custom.b.deep]\nc = 240\n", ("custom", "b", "deep")),
        "deep_parent": ("[custom.b.deep]\nc = 240\n", ("custom", "b")),
        "array_child": ("[[custom.b]]\nc = 240\n", ("custom", "b")),
        "explicit_parent": (
            "[custom]\nk = 1\n\n[custom.b]\nc = 240\n",
            ("custom", "b"),
        ),
        "explicit_parent_tail": (
            "[custom]\nk = 1\n\n[custom.b]\nc = 240\n\n# end\n",
            ("custom", "b"),
        ),
    }
    news = {
        "scalar": 60,
        "list": [1, 2],
        "empty_list": [],
        "changed": {"c": 241},
        "more": {"c": 240, "d": 1},
        "empty_table": {},
        "super_table": {"d": {"e": 1}},
        "rows": [{"c": 1}, {"c": 2}],
    }
    cases = []
    for layout_name, (original, target) in layouts.items():
        config = parsed(original)
        for new_name, new in news.items():
            edited = copy.deepcopy(config)
            parent = edited
            for step in target[:-1]:
                parent = parent[step]
            parent[target[-1]] = copy.deepcopy(new)
            name = f"hidden {layout_name} child_to_{new_name}"
            cases.append(save_case(name, original, edited))
        edited = copy.deepcopy(config)
        parent = edited
        for step in target[:-1]:
            parent = parent[step]
        parent["k"] = 7
        cases.append(
            save_case(f"hidden {layout_name} new_key_beside", original, edited)
        )
        edited = copy.deepcopy(config)
        parent = edited
        for step in target[:-1]:
            parent = parent[step]
        parent.update({target[-1]: 60, "k": 7})
        cases.append(
            save_case(f"hidden {layout_name} scalar_and_key", original, edited)
        )
        edited = copy.deepcopy(config)
        edited[target[0]] = 5
        cases.append(save_case(f"hidden {layout_name} top_to_scalar", original, edited))
        edited = copy.deepcopy(config)
        edited["fresh"] = {"x": 1}
        cases.append(save_case(f"hidden {layout_name} new_section", original, edited))
        edited = copy.deepcopy(config)
        edited["added"] = 1
        cases.append(save_case(f"hidden {layout_name} root_key", original, edited))
        edited = copy.deepcopy(config)
        parent = edited
        for step in target[:-1]:
            parent = parent[step]
        parent["k"] = 7
        edited["added"] = 1
        cases.append(
            save_case(f"hidden {layout_name} new_key_and_root_key", original, edited)
        )
        edited = copy.deepcopy(config)
        edited["added"] = 1
        parent = edited
        for step in target[:-1]:
            parent = parent[step]
        parent[target[-1]] = 60
        cases.append(
            save_case(f"hidden {layout_name} root_key_and_scalar", original, edited)
        )
        edited = copy.deepcopy(config)
        parent = edited
        for step in target[:-1]:
            parent = parent[step]
        parent[target[-1]] = 60
        edited["added"] = 1
        cases.append(
            save_case(f"hidden {layout_name} scalar_and_root_key", original, edited)
        )
    return cases


def template_cases() -> list[dict[str, Any]]:
    """The saves of the feedback settings on the shipped template, one after the other, as the
    page makes them: custom values, then a list of presets, then the reset."""
    template = (REPO / "config.toml.default").read_text(encoding="utf-8")
    defaults = parsed(template)["feedback"]
    first = {
        "backend_max_wait": 99,
        "skill_dirs": ["a"],
        "local_image_dirs": ["b"],
        "extra_key": "kept",
    }
    update = {
        "frontend_countdown": 123,
        "resubmit_prompt": "mine",
        "prompt_suffix": "\nend",
        "resubmit_followups": ["a", "b é"],
        "resubmit_mode": "rotate",
        "prompt_suffix_presets": [{"phase": "p", "label": "l", "suffix": "s"}],
    }
    reset = {
        key: defaults[key]
        for key in (
            "backend_max_wait",
            "frontend_countdown",
            "resubmit_prompt",
            "resubmit_followups",
            "resubmit_mode",
            "prompt_suffix",
            "prompt_suffix_presets",
            "skill_dirs",
            "local_image_dirs",
        )
    }
    cases = []
    for variant, steps in {
        "with_extra_key": [first, update, reset],
        "no_extra_key": [{}, update, reset],
        "presets_twice": [
            update,
            {"prompt_suffix_presets": [{"phase": "x", "suffix": "y"}, {"label": "z"}]},
            {"prompt_suffix_presets": []},
            {"prompt_suffix_presets": [{"phase": "again", "suffix": ""}]},
            reset,
        ],
    }.items():
        text = template
        for index, change in enumerate(steps):
            config = parsed(text)
            config["feedback"].update(copy.deepcopy(change))
            case = save_case(f"template {variant} step={index}", text, config)
            cases.append(case)
            text = case["out"]["ok"]
    return cases


def main() -> None:
    cases = [
        *section_cases(),
        *root_cases(),
        *table_cases(),
        *array_cases(),
        *shape_cases(),
        *table_over_value_cases(),
        *hidden_cases(),
        *template_cases(),
    ]
    names = [case["name"] for case in cases]
    assert len(names) == len(set(names)), "case names must be unique"
    write_vectors(
        "config_toml_edits",
        {"save": cases, "tomlkit_version": tomlkit.__version__},
    )


main()
