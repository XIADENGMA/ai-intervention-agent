"""Bug report form must name a version command that matches the README quick start.

README leads with the ``ai-intervention-agent`` binary, which ``pip show`` cannot see. The form
must point at ``ai-intervention-agent --version``, list the stdio start of that binary first
among the ways the server was started, and the CLI must have the ``--version`` flag, which prints
the package name and the version of the workspace and exits 0.

Before the cutover the README led with ``uvx ai-intervention-agent`` and the flag was checked
by calling the argument parser of the Python server. The CLI is ``cli.rs`` now, and the form
and the README no longer name ``uvx``.
"""

from __future__ import annotations

import re
import tomllib
from pathlib import Path

import yaml

REPO_ROOT = Path(__file__).resolve().parent.parent
FORM = REPO_ROOT / ".github" / "ISSUE_TEMPLATE" / "bug_report.yml"
README = REPO_ROOT / "README.md"
CRATE = REPO_ROOT / "crates" / "ai-intervention-agent"
CLI = CRATE / "src" / "cli.rs"
COMMAND = "ai-intervention-agent --version"
BY_PATH_COMMAND = "./ai-intervention-agent --version"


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
        assert COMMAND not in _code_spans(f"`{BY_PATH_COMMAND}`")


class TestTheFormIsFound:
    def test_the_fields_that_are_checked_exist(self) -> None:
        fields = _fields()
        assert {"version", "install-channel"} <= set(fields)
        assert fields["install-channel"]["type"] == "dropdown"
        assert len(fields["install-channel"]["attributes"]["options"]) >= 2


class TestTheVersionFieldNamesAWorkingCommand:
    def test_it_names_the_command_of_the_cli(self) -> None:
        spans = _code_spans(_fields()["version"]["attributes"]["description"])
        # The command is a span of its own, not a part of a longer one.
        assert COMMAND in spans

    def test_it_does_not_send_anyone_to_pip_show(self) -> None:
        description = _fields()["version"]["attributes"]["description"]
        assert "pip show" not in description, (
            "pip does not see the binary: `pip show` fails there"
        )

    def test_the_cli_has_that_flag(self) -> None:
        # clap adds ``--version`` to a command that names a version: it prints the name
        # of the command and the version of the package, and the status is 0.
        assert '#[command(name = "ai-intervention-agent", version' in CLI.read_text(
            encoding="utf-8"
        )

    def test_the_version_it_prints_is_the_one_of_the_workspace(self) -> None:
        manifest = tomllib.loads((CRATE / "Cargo.toml").read_text(encoding="utf-8"))
        assert manifest["package"]["name"] == "ai-intervention-agent"
        assert manifest["package"]["version"] == {"workspace": True}


class TestTheInstallChannelsStartWithTheOneTheReadmeLeadsWith:
    def test_the_readme_leads_with_the_binary_as_the_command_of_the_client(
        self,
    ) -> None:
        readme = README.read_text(encoding="utf-8")
        start = readme.index("## Quick start")
        end = readme.find("\n## ", start + 1)
        quick_start = readme[start : end if end != -1 else len(readme)]
        assert '"command": "ai-intervention-agent"' in quick_start

    def test_the_first_channel_of_the_form_is_that_start(self) -> None:
        first = _fields()["install-channel"]["attributes"]["options"][0]
        assert "stdio" in first
        assert "`ai-intervention-agent`" in first
