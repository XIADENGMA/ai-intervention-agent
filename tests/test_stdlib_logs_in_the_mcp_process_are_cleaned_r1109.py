"""The standard-library log lines of the MCP process are cleaned like those of the Web UI.

Two paths lead to stderr
========================

``enhanced_logging`` routes every record to loguru (``InterceptHandler`` on the root logger), and the
loguru sink cleans the message first (``_sanitize_and_escape``): a newline, a carriage return and a
NUL byte are written as ``\\n``, ``\\r`` and ``\\x00`` (a message cannot forge a second log line), and
keys, passwords and URL credentials become ``***REDACTED***``. The Web UI process runs on that path.

The MCP process does not. ``server.py`` empties the handlers of the root logger and puts a plain
``StreamHandler`` there. Every record of a module that logs through the standard library
(``task_queue``, ``config_manager``, ``config_utils``, ``file_validator``, ``i18n``, the FastMCP
middleware loggers, and the libraries) reached stderr as it was: a task id with a line break wrote
two lines, and a token in an error text was written in full. The stderr of the MCP process is the log
panel of the MCP client.

Contract
========

1. ``sanitize_log_text`` is the one cleaning step; the loguru patcher uses it, so the two paths cannot
   differ. It cleans the secrets first and writes the control characters out afterwards: after the
   escape a line break is the two characters ``\\n``, the letter in front of ``sk-`` takes the word
   boundary of the key rules away, and a key at the start of a line was written in full (on both paths,
   since the first version of the patcher).
2. ``SanitizingFilter`` applies it to the formatted message of a record and to nothing else (the
   traceback of ``exc_info`` is written as it was); a message that cannot be formatted is replaced by
   its template and the name of the error, never by the raw arguments.
3. The handler that ``server.py`` installs carries the filter, and so does every handler on the root
   logger of a process that imported the server.

Matrix
======

A. The real start-up path in a child process: records through the loggers of the real modules reach
   stderr cleaned, one line per record, with the traceback of an exception intact.
B. ``sanitize_log_text`` and the loguru patcher agree on a set of texts.
C. The filter on records made by hand: arguments, mapping arguments, a percent sign, bad arguments,
   a message that is not a string, ``exc_info`` kept, the record kept (returns true).
D. Every root handler of the child process has the filter.
"""

from __future__ import annotations

import logging
import os
import re
import subprocess
import sys
import textwrap
from pathlib import Path
from typing import Any

import pytest

from ai_intervention_agent import enhanced_logging as el

REPO_ROOT = Path(__file__).resolve().parent.parent

KEY = "sk-" + "a1B2c3D4e5F6g7H8i9J0k1L2m3N4"
PASSWORD = "password=hunter2hunter2"
LINE_START = re.compile(r"^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2},\d{3} - ")


def _run_child(script: str, tmp_path: Path) -> subprocess.CompletedProcess[str]:
    env = dict(os.environ)
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    env["PYTHONIOENCODING"] = "utf-8"
    env["AI_INTERVENTION_AGENT_CONFIG_FILE"] = str(tmp_path / "config.toml")
    env.pop("PYTHONPYCACHEPREFIX", None)
    probe = tmp_path / "probe.py"
    probe.write_text(textwrap.dedent(script), encoding="utf-8")
    return subprocess.run(
        [sys.executable, str(probe)],
        capture_output=True,
        text=True,
        encoding="utf-8",
        timeout=120,
        cwd=tmp_path,
        env=env,
        check=False,
    )


def _record(
    msg: Any,
    args: Any = None,
    exc_info: Any = None,
    level: int = logging.WARNING,
) -> logging.LogRecord:
    return logging.LogRecord(
        "ai_intervention_agent.test", level, __file__, 1, msg, args, exc_info
    )


def _formatted(record: logging.LogRecord) -> str:
    return logging.Formatter("%(message)s").format(record)


CHILD_SCRIPT = f"""
    import logging
    import ai_intervention_agent.server

    log = logging.getLogger("ai_intervention_agent.task_queue")
    log.warning("task %s failed with key %s", "t-1", {KEY!r})
    log.warning("a password in the text: {PASSWORD}")
    log.warning("two\\nlines and a forged line\\n2026-01-01 00:00:00,000 - fake - ERROR - forged")
    log.warning("carriage\\rreturn and a nul\\x00byte")
    log.warning("first line\\n{KEY}")
    log.warning("progress %s%%", 100)
    log.warning("bad arguments %d", "not a number")
    log.warning("mapping %(who)s", {{"who": "ada"}})
    try:
        raise RuntimeError("boom")
    except RuntimeError:
        log.error("with a traceback", exc_info=True)
    unfiltered = [
        repr(h)
        for h in logging.getLogger().handlers
        if not any(type(f).__name__ == "SanitizingFilter" for f in h.filters)
    ]
    print("UNFILTERED=" + repr(unfiltered))
"""


@pytest.fixture(scope="module")
def child(
    tmp_path_factory: pytest.TempPathFactory,
) -> subprocess.CompletedProcess[str]:
    return _run_child(CHILD_SCRIPT, tmp_path_factory.mktemp("r1109"))


class TestTheRealStartUpPath:
    """A + D: the child imports the server, so it has the handlers the MCP process has."""

    def test_the_child_ran(self, child: subprocess.CompletedProcess[str]) -> None:
        assert child.returncode == 0, child.stderr

    def test_the_key_and_the_password_are_not_written(
        self, child: subprocess.CompletedProcess[str]
    ) -> None:
        assert KEY not in child.stderr
        assert "hunter2hunter2" not in child.stderr
        assert child.stderr.count("***REDACTED***") >= 2

    def test_a_line_break_cannot_forge_a_second_line(
        self, child: subprocess.CompletedProcess[str]
    ) -> None:
        lines = child.stderr.splitlines()
        assert "two\\nlines and a forged line\\n2026-01-01" in child.stderr
        assert not any(line.startswith("2026-01-01") for line in lines)
        assert "carriage\\rreturn and a nul\\x00byte" in child.stderr
        assert "\x00" not in child.stderr
        assert "\r" not in child.stderr

    def test_each_record_is_one_line_apart_from_its_traceback(
        self, child: subprocess.CompletedProcess[str]
    ) -> None:
        lines = child.stderr.splitlines()
        records = [line for line in lines if LINE_START.match(line)]
        assert len(records) == 9, child.stderr
        traceback_start = next(
            i for i, line in enumerate(lines) if line.startswith("Traceback")
        )
        assert all(LINE_START.match(line) for line in lines[:traceback_start])

    def test_a_percent_sign_and_bad_arguments_cause_no_logging_error(
        self, child: subprocess.CompletedProcess[str]
    ) -> None:
        assert "Logging error" not in child.stderr
        assert "progress 100%" in child.stderr
        assert "mapping ada" in child.stderr
        assert "bad arguments %d" in child.stderr
        assert "not a number" not in child.stderr

    def test_the_traceback_is_still_there(
        self, child: subprocess.CompletedProcess[str]
    ) -> None:
        assert "with a traceback" in child.stderr
        assert "Traceback (most recent call last)" in child.stderr
        assert "RuntimeError: boom" in child.stderr

    def test_every_root_handler_carries_the_filter(
        self, child: subprocess.CompletedProcess[str]
    ) -> None:
        assert "UNFILTERED=[]" in child.stdout, child.stdout


SAMPLES = [
    "",
    "plain text",
    "a line\nbreak",
    "a carriage\rreturn",
    "nul\x00inside",
    "all\r\nthree\x00together",
    f"key {KEY} inside",
    PASSWORD,
    "https://user:secret123@example.com/path",
    "unicode: 中文 ✓ \u2028 end",
    "trailing newline\n",
]


class TestOneCleaningStep:
    @pytest.mark.parametrize("text", SAMPLES)
    def test_the_loguru_patcher_and_the_helper_agree(self, text: str) -> None:
        record = {"message": text}
        el._sanitize_and_escape(record)
        assert record["message"] == el.sanitize_log_text(text)

    def test_text_without_anything_to_clean_is_returned_as_it_is(self) -> None:
        assert el.sanitize_log_text("plain text, 100% fine") == "plain text, 100% fine"

    def test_the_three_control_characters_are_written_out(self) -> None:
        assert el.sanitize_log_text("a\x00b\nc\rd") == "a\\x00b\\nc\\rd"

    def test_the_cleaning_is_idempotent(self) -> None:
        once = el.sanitize_log_text(f"x\n{KEY}")
        assert el.sanitize_log_text(once) == once


SECRETS = {
    "an sk- key": KEY,
    "a GitHub token": "ghp_" + "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8",
    "an AWS key id": "AKIA" + "ABCDEFGHIJKLMNOP",
    "a Hugging Face token": "hf_" + "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7",
    "a JWT": "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c",
}
SEPARATORS = ["\n", "\r", "\x00", "\r\n", "\n\n", " ", "\n  "]


class TestASecretAtTheStartOfALine:
    """The escape of a line break must not hide the secret that follows it from the key rules."""

    @pytest.mark.parametrize("kind", sorted(SECRETS))
    @pytest.mark.parametrize("separator", SEPARATORS)
    def test_the_helper_the_patcher_and_the_filter_redact_it(
        self, kind: str, separator: str
    ) -> None:
        secret = SECRETS[kind]
        text = f"first line{separator}{secret}"

        assert secret not in el.sanitize_log_text(text)

        patched = {"message": text}
        el._sanitize_and_escape(patched)
        assert secret not in patched["message"]

        record = _record("%s", (text,))
        el.SanitizingFilter().filter(record)
        assert secret not in _formatted(record)

    def test_what_is_written_has_no_raw_control_character_left(self) -> None:
        cleaned = el.sanitize_log_text(f"a\n{KEY}\r\x00end")
        assert "\n" not in cleaned and "\r" not in cleaned and "\x00" not in cleaned
        assert cleaned == "a\\n***REDACTED***\\r\\x00end"


class TestTheFilter:
    def test_the_record_is_kept(self) -> None:
        assert el.SanitizingFilter().filter(_record("plain")) is True

    def test_arguments_are_filled_in_and_cleaned(self) -> None:
        record = _record("key %s", (KEY,))
        el.SanitizingFilter().filter(record)
        assert KEY not in _formatted(record)
        assert "***REDACTED***" in _formatted(record)

    def test_the_arguments_are_gone_so_a_percent_sign_is_safe(self) -> None:
        record = _record("progress %s%%", (100,))
        el.SanitizingFilter().filter(record)
        assert record.args is None
        assert _formatted(record) == "progress 100%"

    def test_mapping_arguments(self) -> None:
        record = _record("hello %(who)s", ({"who": "ada\nlovelace"},))
        el.SanitizingFilter().filter(record)
        assert _formatted(record) == "hello ada\\nlovelace"

    def test_arguments_that_cannot_be_filled_in_are_never_written(self) -> None:
        record = _record("value %d", ("secret-looking-argument",))
        el.SanitizingFilter().filter(record)
        text = _formatted(record)
        assert "secret-looking-argument" not in text
        assert text.startswith("value %d")
        assert "TypeError" in text

    def test_a_message_that_is_not_a_string(self) -> None:
        record = _record(ValueError(f"bad\n{KEY}"))
        el.SanitizingFilter().filter(record)
        text = _formatted(record)
        assert "\n" not in text
        assert KEY not in text

    def test_a_message_that_cannot_be_turned_into_text(self) -> None:
        class Unprintable:
            def __str__(self) -> str:
                raise RuntimeError("no text")

        record = _record(Unprintable(), ("x",))
        el.SanitizingFilter().filter(record)
        assert "RuntimeError" in _formatted(record) or "TypeError" in _formatted(record)

    def test_the_traceback_is_not_touched(self) -> None:
        try:
            raise RuntimeError("boom\nsecond line")
        except RuntimeError:
            record = _record("failed", exc_info=sys.exc_info(), level=logging.ERROR)
        el.SanitizingFilter().filter(record)
        text = logging.Formatter("%(message)s").format(record)
        assert text.startswith("failed\nTraceback (most recent call last)")
        assert "RuntimeError: boom\nsecond line" in text

    def test_it_is_a_standard_filter(self) -> None:
        assert isinstance(el.SanitizingFilter(), logging.Filter)
