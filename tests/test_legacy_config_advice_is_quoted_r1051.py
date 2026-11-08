"""R1051 — the ``rm -rf`` the macOS legacy-config warning suggests is safe to paste.

Why this exists
---------------
When ``~/.config/ai-intervention-agent/`` and the Apple standard directory both hold a config and
the two differ, ``find_config_file`` keeps the standard one and logs a warning that tells the
reader to check the leftover and then delete it with a command in backticks.  The command was
``rm -rf {legacy_macos_dir}`` with the path written as it is.  The other advice of the same
function (the ``mkdir`` / ``mv`` / ``rmdir`` of the failed migration) goes through
``shlex.quote``; this one did not.  A home directory with a space in it (``/Users/Jo Doe``) made
the pasted command remove ``/Users/Jo`` and ``Doe/.config/ai-intervention-agent`` instead of the
one directory, and an apostrophe in the name left a quote open.

What these tests pin
--------------------
* the command in the warning reads back, by shell rules (``shlex.split``), as exactly
  ``rm -rf <the leftover directory>``: for a home with a space, for one with a space and an
  apostrophe, and for one with ``$``, ``;``, double quotes and ``&``;
* an ordinary path stays as it was (no quotes are added where none are needed).

Pattern: C (runtime) — the real ``find_config_file`` runs over a throwaway home, as in R113.
"""

from __future__ import annotations

import re
import shlex
import unittest
from pathlib import Path

from tests.test_macos_legacy_xdg_config_r113 import _R113TestBase


class _OddHome(_R113TestBase):
    """The R113 layout, with the home directory renamed to ``self.home_name``."""

    home_name = "home"

    def setUp(self) -> None:
        super().setUp()
        self._home = Path(self._tmp.name) / self.home_name
        self._home.mkdir()
        self._mac_standard_dir = (
            self._home / "Library" / "Application Support" / "ai-intervention-agent"
        )
        self._mac_standard_file = self._mac_standard_dir / "config.toml"
        self._xdg_legacy_dir = self._home / ".config" / "ai-intervention-agent"
        self._xdg_legacy_file = self._xdg_legacy_dir / "config.toml"

    def _advice(self) -> str:
        from ai_intervention_agent.config_manager import find_config_file

        with self._patch_macos_environment():
            self._create_standard_config('standard = "yes"\n')
            self._create_xdg_legacy_config('legacy = "yes"\n')
            with self.assertLogs(
                "ai_intervention_agent.config_manager", level="WARNING"
            ) as logs:
                find_config_file()
        found = re.findall(r"`([^`]+)`", "\n".join(logs.output))
        commands = [text for text in found if text.startswith("rm ")]
        self.assertEqual(len(commands), 1, f"one rm command in the warning: {found}")
        return commands[0]


class TestHomeWithASpace(_OddHome):
    home_name = "Jo Doe"

    def test_the_command_removes_the_one_leftover_directory(self) -> None:
        self.assertEqual(
            shlex.split(self._advice()), ["rm", "-rf", str(self._xdg_legacy_dir)]
        )


class TestHomeWithASpaceAndAnApostrophe(_OddHome):
    home_name = "Jo Doe's home"

    def test_the_command_removes_the_one_leftover_directory(self) -> None:
        self.assertEqual(
            shlex.split(self._advice()), ["rm", "-rf", str(self._xdg_legacy_dir)]
        )


class TestHomeWithShellCharacters(_OddHome):
    home_name = 'a $HOME; "b" & c'

    def test_the_command_removes_the_one_leftover_directory(self) -> None:
        self.assertEqual(
            shlex.split(self._advice()), ["rm", "-rf", str(self._xdg_legacy_dir)]
        )


class TestOrdinaryHome(_OddHome):
    home_name = "jdoe"

    def test_a_path_that_needs_no_quotes_gets_none(self) -> None:
        self.assertEqual(self._advice(), f"rm -rf {self._xdg_legacy_dir}")


if __name__ == "__main__":
    unittest.main()
