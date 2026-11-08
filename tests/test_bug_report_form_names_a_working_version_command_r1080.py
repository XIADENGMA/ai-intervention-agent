"""R1080: the bug report form tells the reporter how to read the version in a way that works for the install the README leads with.

``.github/ISSUE_TEMPLATE/bug_report.yml`` asked for the version as "`pip show ai-intervention-agent` or the
version the extension's settings page shows".  The README's quick start is ``uvx ai-intervention-agent``; that
installs into no environment that ``pip`` can see, so there ``pip show`` answers "Package(s) not found" (or gives
the version of some other copy), and the form's list of install channels had no entry for ``uvx`` at all.  The
CLI has a ``--version`` flag for exactly this question.

What this module pins:

* the version field names ``ai-intervention-agent --version`` (and ``uvx ai-intervention-agent --version``,
  the way to run it for the install the README leads with) and no longer sends anyone to ``pip show``;
* the CLI has that flag: it prints its name and the version, and exits 0;
* the list of install channels starts with the one the README leads with, ``uvx``.

Pattern: A (issue form vs. CLI and README).
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest
import yaml

from ai_intervention_agent.server import _build_arg_parser, _resolve_server_version

REPO_ROOT = Path(__file__).resolve().parent.parent
FORM = REPO_ROOT / ".github" / "ISSUE_TEMPLATE" / "bug_report.yml"
README = REPO_ROOT / "README.md"
COMMAND = "ai-intervention-agent --version"
UVX_COMMAND = "uvx ai-intervention-agent --version"


def _fields() -> dict[str, dict]:
    form = yaml.safe_load(FORM.read_text(encoding="utf-8"))
    return {item["id"]: item for item in form["body"] if "id" in item}


def _code_spans(text: str) -> list[str]:
    """What the text puts between backticks: one command per span."""
    return re.findall(r"`([^`]+)`", text)


class TestTheScannerTellsTheDifference:
    def test_code_spans_are_what_is_between_backticks(self) -> None:
        text = "a `x y` b `z` c"
        assert _code_spans(text) == ["x y", "z"]
        assert COMMAND not in _code_spans(f"`{UVX_COMMAND}`")


class TestTheFormIsFound:
    def test_the_fields_that_are_checked_exist(self) -> None:
        fields = _fields()
        assert {"version", "install-channel"} <= set(fields)
        assert fields["install-channel"]["type"] == "dropdown"
        assert len(fields["install-channel"]["attributes"]["options"]) >= 2


class TestTheVersionFieldNamesAWorkingCommand:
    def test_it_names_the_command_of_the_cli_and_the_uvx_way_to_run_it(self) -> None:
        spans = _code_spans(_fields()["version"]["attributes"]["description"])
        # Each command is a span of its own: the uvx one contains the other as text.
        assert COMMAND in spans
        assert UVX_COMMAND in spans

    def test_it_does_not_send_anyone_to_pip_show(self) -> None:
        description = _fields()["version"]["attributes"]["description"]
        assert "pip show" not in description, (
            "pip does not see what uvx runs: `pip show` fails there"
        )

    def test_the_cli_has_that_flag(self, capsys: pytest.CaptureFixture[str]) -> None:
        with pytest.raises(SystemExit) as raised:
            _build_arg_parser().parse_args(["--version"])
        assert raised.value.code == 0
        assert capsys.readouterr().out.strip() == (
            f"ai-intervention-agent {_resolve_server_version()}"
        )


class TestTheInstallChannelsStartWithTheOneTheReadmeLeadsWith:
    def test_the_readme_leads_with_uvx(self) -> None:
        readme = README.read_text(encoding="utf-8")
        quick_start = readme[readme.index("## Quick start") :]
        assert '"command": "uvx"' in quick_start[:1200]
        assert '"args": ["ai-intervention-agent"]' in quick_start[:1200]

    def test_the_first_channel_of_the_form_is_uvx(self) -> None:
        first = _fields()["install-channel"]["attributes"]["options"][0]
        assert "`uvx ai-intervention-agent`" in first
