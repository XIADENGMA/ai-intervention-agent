"""Legacy-config warning ``rm -rf`` advice must be safe to paste into a shell.

When two config directories disagree, the warning suggests deleting the leftover
with ``rm -rf`` in backticks. That path must go through the same quoting as other
shell advice. These tests run the real ``find_config_file`` over throwaway homes
with spaces and special characters in the path name.
"""

from __future__ import annotations

import re
import shlex
import unittest
from pathlib import Path

from tests.test_macos_legacy_xdg_config_r113 import _R113TestBase


class _OddHome(_R113TestBase):
    """Legacy dual-config layout, with the home directory renamed to ``self.home_name``."""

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
