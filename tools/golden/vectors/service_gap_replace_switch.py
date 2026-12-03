"""Record what `web_ui.replace_older_web_ui` becomes when a config file says it.

`test_an_older_web_ui_that_nobody_uses_is_replaced.py` tests `_switch_is_on` on 34 values and
reads the switch from a real `config.toml` for ten more. The Rust port has no `_switch_is_on`.
The loader of the config file turns the value into a bool before the manager sees it. So each
case here is a line of a `[web_ui]` table, and the answer is what `get_web_ui_config()` makes of
it, after the whole path of the file, the validation and the word list.

The lines hold every value of the two parameter lists that TOML can write, and a few more. `None`
and a bare `object()` cannot come out of a file, so they are not cases: no path of the port
delivers them.
"""

from __future__ import annotations

import os
import tempfile
from pathlib import Path
from typing import Any
from unittest import mock

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import service_manager as sm  # noqa: E402
from ai_intervention_agent.config_manager import ConfigManager  # noqa: E402

# `TestTheSwitchValue.test_what_turns_it_off`, as TOML.
OFF_VALUES = [
    "false",
    "0",
    "0.0",
    '"false"',
    '"False"',
    '"FALSE"',
    '" false "',
    '"0"',
    '"no"',
    '"No"',
    '"n"',
    '"off"',
    '"OFF"',
    '"Disabled"',
]

# `TestTheSwitchValue.test_everything_else_leaves_it_on`, as TOML.
ON_VALUES = [
    "true",
    "1",
    "2",
    "-1",
    "0.5",
    '"true"',
    '"TRUE"',
    '"1"',
    '"yes"',
    '"on"',
    '"y"',
    '""',
    '"  "',
    '"maybe"',
    '"falsey"',
    '"nope"',
    "[]",
    "{}",
]

# `TestTheSwitchComesFromTheFile`.
FILE_VALUES = [
    "false",
    "true",
    '"no"',
    '"off"',
    '"0"',
    '"false"',
    '"n"',
    '"maybe"',
    '"nonsense"',
    "[]",
    "3.5",
]

# Neighbours that a person could write.
MORE_VALUES = [
    '"FALSE "',
    '"\\tfalse"',
    '"No "',
    '"disabled"',
    '" Disabled "',
    '"NO"',
    '"N"',
    '"f"',
    '"F"',
    '"t"',
    '"True"',
    '"on "',
    '"enabled"',
    "0.0e0",
    "-0.0",
    "1.0",
    "[false]",
    "[0]",
    '["no"]',
    "{ x = 1 }",
    "9007199254740993",
    "-9007199254740993",
]


def web_ui_switch(line: str | None) -> bool:
    """`get_web_ui_config()` for a `config.toml` whose `[web_ui]` holds `line`."""
    with tempfile.TemporaryDirectory(prefix="aiia-switch-") as folder:
        path = Path(folder) / "config.toml"
        body = "port = 8080" if line is None else f"replace_older_web_ui = {line}"
        path.write_text(f"[web_ui]\n{body}\n", encoding="utf-8")
        manager = ConfigManager(str(path))
        with mock.patch.object(sm, "get_config", lambda: manager):
            with mock.patch.dict(os.environ):
                for name in (
                    sm._ENV_WEB_UI_HOST,
                    sm._ENV_WEB_UI_PORT,
                    sm._ENV_WEB_UI_LANGUAGE,
                ):
                    os.environ.pop(name, None)
                sm.invalidate_web_ui_config_cache()
                config, _ = sm.get_web_ui_config()
                sm.invalidate_web_ui_config_cache()
    return config.replace_older_web_ui


def main() -> None:
    cases: list[dict[str, Any]] = []
    seen: set[str | None] = set()
    for line in [None, *OFF_VALUES, *ON_VALUES, *FILE_VALUES, *MORE_VALUES]:
        if line in seen:
            continue
        seen.add(line)
        cases.append({"line": line, "out": web_ui_switch(line)})
    write_vectors("service_gap_replace_switch", {"cases": cases})


if __name__ == "__main__":
    main()
