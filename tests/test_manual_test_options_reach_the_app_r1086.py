"""R1086: every option of ``scripts/manual_test.py`` changes what the app reads, and nothing names a retired key as a live one.

``manual_test.py --timeout 60`` wrote ``feedback.timeout``.  That is the old name of
``feedback.backend_max_wait`` (R795): ``get_compat_config`` reads it only when the new key is
missing, and the config loader merges the defaults first, so the new key is always there - the
script printed "set the feedback timeout to 60 s" and the app went on with 600.  The same script
printed the HTTP request timeout of the Web UI client (``web_ui.http_request_timeout``) under
the label "feedback timeout", its help said the default is 300 (it is 600), and it accepted
``--timeout 5``, which the key silently turns into 10.

Around it, other texts named the retired keys as if they were live: the clamp warnings of
``FeedbackConfig`` (``feedback.timeout``, ``feedback.auto_resubmit_timeout``) and ``WebUIConfig``
(``timeout``, ``max_retries``, ``retry_delay``), the debug line and docstring of the
``frontend_countdown`` hot-reload callback, and the module list of the API index.

What is pinned here, with the real config loader and the app's own readers:

* each option of the script (``--timeout``, ``--resubmit-prompt``, ``--prompt-suffix``,
  ``--port``) changes the value the app then reads (``--host`` is R855's);
* the range the script accepts for ``--timeout`` is the range the key has at load, and the
  key's default is the one in the template;
* the help and the printed configuration name the key and the real default, and the HTTP
  settings are labelled as HTTP settings;
* no ``.py`` file of the package or of ``scripts/``, no page script, template, locale or panel
  file names a retired dotted key (``LEGACY_KEY_ALIASES`` is the list), and the dotted label a
  ``clamp_value`` call gives is a key the template has;
* the clamp warnings of the two models name the keys a user wrote.
"""

from __future__ import annotations

import ast
import contextlib
import importlib.util
import logging
import os
import re
import socket
import sys
import tomllib
from argparse import Namespace
from collections.abc import Iterator
from pathlib import Path
from types import ModuleType
from typing import Any
from unittest.mock import patch

import pytest

from ai_intervention_agent import server_config, service_manager
from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.config_utils import LEGACY_KEY_ALIASES
from ai_intervention_agent.runtime_constants import (
    AUTO_RESUBMIT_TIMEOUT_MIN,
    FEEDBACK_TIMEOUT_DEFAULT,
    FEEDBACK_TIMEOUT_MAX,
    FEEDBACK_TIMEOUT_MIN,
)

REPO = Path(__file__).resolve().parent.parent
PACKAGE = REPO / "src" / "ai_intervention_agent"
SCRIPT = REPO / "scripts" / "manual_test.py"
TEMPLATE = REPO / "config.toml.default"
ENV_HOST = "AI_INTERVENTION_AGENT_WEB_UI_HOST"

# retired dotted name -> the key that replaced it
RETIRED = {
    f"{section}.{old}": f"{section}.{new}" for section, old, new in LEGACY_KEY_ALIASES
}


def load_manual_test() -> ModuleType:
    """``scripts/manual_test.py`` as a module (it puts ``scripts/`` on ``sys.path``)."""
    spec = importlib.util.spec_from_file_location("_aiia_manual_test_r1086", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    with patch.object(sys, "path", list(sys.path)):
        spec.loader.exec_module(module)
    return module


def options(**given: Any) -> Namespace:
    """What ``parse_arguments`` returns, for the options in ``given``."""
    base: dict[str, Any] = {
        "verbose": False,
        "port": None,
        "host": None,
        "timeout": None,
        "thread_timeout": None,
        "resubmit_prompt": None,
        "prompt_suffix": None,
    }
    return Namespace(**{**base, **given})


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


def template() -> dict[str, Any]:
    return tomllib.loads(TEMPLATE.read_text(encoding="utf-8"))


@contextlib.contextmanager
def real_config(tmp_path: Path, toml: str) -> Iterator[ConfigManager]:
    """A real ``ConfigManager`` over ``toml``, behind every reader the script and the app use."""
    path = tmp_path / "config.toml"
    path.write_text(toml, encoding="utf-8")
    manager = ConfigManager(str(path))
    try:
        with (
            patch.dict(os.environ),
            patch.object(server_config, "get_config", return_value=manager),
            patch.object(service_manager, "get_config", return_value=manager),
            patch.object(service_manager, "_ensure_config_change_callbacks_registered"),
            patch(
                "ai_intervention_agent.config_manager.get_config", return_value=manager
            ),
        ):
            os.environ.pop(ENV_HOST, None)
            service_manager.reset_config_cache_for_testing()
            try:
                yield manager
            finally:
                service_manager.reset_config_cache_for_testing()
    finally:
        manager.shutdown()


# ---- A. each option changes what the app reads ------------------------------------------


PORT = free_port()

# (option, what the script is given, how the app reads it, the value it must read)
READERS = [
    (
        "--timeout",
        {"timeout": 123},
        lambda: server_config.get_feedback_config().timeout,
        123,
    ),
    (
        "--resubmit-prompt",
        {"resubmit_prompt": "again, please"},
        lambda: server_config.get_feedback_config().resubmit_prompt,
        "again, please",
    ),
    (
        "--prompt-suffix",
        {"prompt_suffix": "\nsuffix"},
        lambda: server_config.get_feedback_config().prompt_suffix,
        "\nsuffix",
    ),
    (
        "--port",
        {"port": PORT},
        lambda: service_manager.get_web_ui_config()[0].port,
        PORT,
    ),
]


class TestEveryOptionReachesWhatTheAppReads:
    @pytest.mark.parametrize(
        ("option", "given", "read", "expected"), READERS, ids=[r[0] for r in READERS]
    )
    def test_the_value_the_app_reads_is_the_one_given(
        self,
        tmp_path: Path,
        option: str,
        given: dict[str, Any],
        read: Any,
        expected: Any,
    ) -> None:
        module = load_manual_test()
        with real_config(tmp_path, "[web_ui]\nport = 18080\n"):
            assert read() != expected, "the test must start from another value"
            assert module.setup_test_environment(options(**given)) is True
            service_manager.reset_config_cache_for_testing()
            assert read() == expected

    def test_the_timeout_goes_to_the_key_the_template_documents(
        self, tmp_path: Path
    ) -> None:
        module = load_manual_test()
        with real_config(tmp_path, "") as manager:
            module.setup_test_environment(options(timeout=222))
            assert manager.get_section("feedback")["backend_max_wait"] == 222

    def test_the_old_key_is_not_written(self, tmp_path: Path) -> None:
        module = load_manual_test()
        with real_config(tmp_path, "") as manager:
            module.setup_test_environment(options(timeout=222))
            assert manager.get("feedback.timeout") is None

    def test_what_it_prints_names_the_key(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        module = load_manual_test()
        with real_config(tmp_path, ""):
            module.setup_test_environment(options(timeout=222))
        out = capsys.readouterr().out
        assert "feedback.backend_max_wait" in out
        assert "222" in out


# ---- B. the range it accepts is the range the key has ------------------------------------


class TestTheRangeIsTheKeysRange:
    @pytest.mark.parametrize(
        ("value", "accepted"),
        [
            (FEEDBACK_TIMEOUT_MIN - 1, False),
            (FEEDBACK_TIMEOUT_MIN, True),
            (60, True),
            (FEEDBACK_TIMEOUT_MAX, True),
            (FEEDBACK_TIMEOUT_MAX + 1, False),
            (0, False),
            (-5, False),
        ],
    )
    def test_validate_args(self, value: int, accepted: bool) -> None:
        module = load_manual_test()
        assert module.validate_args(options(timeout=value)) is accepted

    def test_a_refusal_names_the_range(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        module = load_manual_test()
        module.validate_args(options(timeout=FEEDBACK_TIMEOUT_MIN - 1))
        out = capsys.readouterr().out
        assert f"{FEEDBACK_TIMEOUT_MIN}-{FEEDBACK_TIMEOUT_MAX}" in out

    def test_no_timeout_is_not_a_problem(self) -> None:
        module = load_manual_test()
        assert module.validate_args(options()) is True

    @pytest.mark.parametrize(
        ("written", "loaded"),
        [
            (FEEDBACK_TIMEOUT_MIN - 1, FEEDBACK_TIMEOUT_MIN),
            (FEEDBACK_TIMEOUT_MIN, FEEDBACK_TIMEOUT_MIN),
            (FEEDBACK_TIMEOUT_MAX, FEEDBACK_TIMEOUT_MAX),
            (FEEDBACK_TIMEOUT_MAX + 1, FEEDBACK_TIMEOUT_MAX),
        ],
    )
    def test_the_key_has_that_range_at_load(
        self, tmp_path: Path, written: int, loaded: int
    ) -> None:
        with real_config(tmp_path, f"[feedback]\nbackend_max_wait = {written}\n") as m:
            assert m.get_section("feedback")["backend_max_wait"] == loaded
            assert server_config.get_feedback_config().timeout == loaded

    def test_the_key_has_that_default_and_so_has_the_template(
        self, tmp_path: Path
    ) -> None:
        with real_config(tmp_path, "") as manager:
            assert (
                manager.get_section("feedback")["backend_max_wait"]
                == FEEDBACK_TIMEOUT_DEFAULT
            )
        assert template()["feedback"]["backend_max_wait"] == FEEDBACK_TIMEOUT_DEFAULT


# ---- C. the help and the printed configuration -------------------------------------------


def normalised_help(capsys: pytest.CaptureFixture[str]) -> str:
    module = load_manual_test()
    with patch.object(sys, "argv", ["manual_test.py", "--help"]):
        with pytest.raises(SystemExit):
            module.parse_arguments()
    return " ".join(capsys.readouterr().out.split())


class TestTheHelpAndThePrintedConfigurationSayWhatIsTrue:
    def test_the_help_names_the_key_the_range_and_the_default(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        text = normalised_help(capsys)
        assert "feedback.backend_max_wait" in text
        assert f"{FEEDBACK_TIMEOUT_MIN}-{FEEDBACK_TIMEOUT_MAX}" in text
        assert f"没写则 {FEEDBACK_TIMEOUT_DEFAULT}" in text

    def test_the_help_does_not_name_the_old_default(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        text = normalised_help(capsys)
        assert "或300" not in text

    def test_the_feedback_timeout_shown_is_the_feedback_timeout(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        module = load_manual_test()
        toml = (
            "[feedback]\nbackend_max_wait = 123\n"
            "[web_ui]\nport = 18080\nhttp_request_timeout = 45\nhttp_max_retries = 6\n"
        )
        with real_config(tmp_path, toml):
            info = module.get_test_config(options())
            module.display_test_config(info)
        out = capsys.readouterr().out
        assert "反馈超时 (backend_max_wait): 123秒" in out
        assert "HTTP 请求超时: 45秒" in out
        assert "HTTP 重试: 6次" in out
        assert "反馈超时: 45" not in out

    def test_an_option_shows_up_in_the_printed_configuration(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        module = load_manual_test()
        with real_config(tmp_path, "[web_ui]\nport = 18080\n"):
            module.setup_test_environment(options(timeout=222))
            module.display_test_config(module.get_test_config(options(timeout=222)))
        assert "反馈超时 (backend_max_wait): 222秒" in capsys.readouterr().out


# ---- D. nothing names a retired key as a live one ----------------------------------------


def retired_pattern() -> re.Pattern[str]:
    names = "|".join(re.escape(name) for name in sorted(RETIRED))
    # a longer identifier that merely starts with a retired name (a message id such as
    # ``feedback.timeoutMustBeInt``) is not the key; the same word in another section
    # (``notification.retry_delay`` is live) is not either
    return re.compile(rf"(?<![\w.])(?:{names})(?![A-Za-z0-9_])")


def retired_mentions(text: str) -> list[str]:
    return [m.group(0) for m in retired_pattern().finditer(text)]


def texts_that_talk_to_people() -> list[Path]:
    files: list[Path] = []
    files += sorted(PACKAGE.rglob("*.py"))
    files += sorted((REPO / "scripts").rglob("*.py"))
    files += sorted((PACKAGE / "static" / "js").glob("*.js"))
    files += sorted((PACKAGE / "templates").glob("*.html"))
    files += sorted((PACKAGE / "static" / "locales").glob("*.json"))
    files += sorted((REPO / "packages" / "vscode").glob("*.ts"))
    files += sorted((REPO / "packages" / "vscode").glob("*.js"))
    files += sorted((REPO / "packages" / "vscode" / "locales").glob("*.json"))
    return [f for f in files if ".min." not in f.name and "__pycache__" not in f.parts]


def clamp_labels(source: str) -> list[str]:
    """The dotted label of each ``clamp_value(value, low, high, label)`` call in ``source``."""
    labels: list[str] = []
    for node in ast.walk(ast.parse(source)):
        if not isinstance(node, ast.Call):
            continue
        func = node.func
        name = func.id if isinstance(func, ast.Name) else getattr(func, "attr", "")
        if name != "clamp_value":
            continue
        given = list(node.args[3:4]) + [
            kw.value for kw in node.keywords if kw.arg == "field_name"
        ]
        for label in given:
            if (
                isinstance(label, ast.Constant)
                and isinstance(label.value, str)
                and "." in label.value
            ):
                labels.append(label.value)
    return labels


class TestNothingNamesARetiredKeyAsALiveOne:
    def test_the_retired_names_are_the_five_the_loader_maps(self) -> None:
        assert set(RETIRED) == {
            "feedback.timeout",
            "feedback.auto_resubmit_timeout",
            "web_ui.max_retries",
            "web_ui.retry_delay",
            "web_ui.timeout",
        }

    def test_no_file_that_talks_to_people_names_one(self) -> None:
        found = {}
        scanned = set()
        for path in texts_that_talk_to_people():
            scanned.add(str(path.relative_to(REPO)))
            hits = retired_mentions(path.read_text(encoding="utf-8"))
            if hits:
                found[str(path.relative_to(REPO))] = sorted(set(hits))
        # the scan reaches every kind of file it is there to read
        assert {
            "scripts/manual_test.py",
            "scripts/generate_docs.py",
            "src/ai_intervention_agent/server_config.py",
            "src/ai_intervention_agent/web_ui_config_sync.py",
            "src/ai_intervention_agent/static/js/app.js",
            "src/ai_intervention_agent/templates/web_ui.html",
            "src/ai_intervention_agent/static/locales/en.json",
            "packages/vscode/extension.ts",
            "packages/vscode/locales/en.json",
        } <= scanned
        assert found == {}, (
            "these name a retired key as if it were live; name the current one: "
            + ", ".join(f"{old} -> {new}" for old, new in RETIRED.items())
        )

    def test_the_dotted_clamp_labels_are_keys_the_template_has(self) -> None:
        known = template()
        bad = []
        labels: list[str] = []
        for path in sorted(PACKAGE.rglob("*.py")):
            for label in clamp_labels(path.read_text(encoding="utf-8")):
                labels.append(label)
                section, _, key = label.partition(".")
                if key not in known.get(section, {}):
                    bad.append(f"{path.relative_to(REPO)}: {label}")
        assert bad == []
        # the scan sees the labels it is there to check
        assert {
            "feedback.backend_max_wait",
            "feedback.frontend_countdown",
            "web_ui.http_request_timeout",
            "web_ui.http_max_retries",
            "web_ui.http_retry_delay",
        } <= set(labels)


class TestTheScannersFindWhatIsThere:
    @pytest.mark.parametrize("name", sorted(RETIRED))
    def test_each_retired_name_is_found(self, name: str) -> None:
        assert retired_mentions(f'logger.warning("{name} is wrong")') == [name]
        assert retired_mentions(f"# {name}\n") == [name]
        assert retired_mentions(f'cfg.set("{name}", 1)') == [name]

    def test_the_current_names_are_not_found(self) -> None:
        for new in RETIRED.values():
            assert retired_mentions(f"use {new}") == []

    def test_a_longer_identifier_is_not_the_key(self) -> None:
        assert retired_mentions('"feedback.timeoutMustBeInt"') == []
        assert retired_mentions("feedback.timeout_ms") == []

    def test_the_same_word_in_another_section_is_not_the_key(self) -> None:
        assert retired_mentions("notification.retry_delay") == []
        assert retired_mentions("other.web_ui.timeout") == []

    def test_clamp_labels_are_read_from_the_fourth_argument_or_the_keyword(
        self,
    ) -> None:
        source = (
            'clamp_value(v, 1, 2, "a.b")\n'
            'clamp_value(v, 1, 2, field_name="c.d")\n'
            'clamp_value(v, 1, 2, "plain")\n'
            "clamp_value(v, 1, 2, label)\n"
            'other(v, 1, 2, "e.f")\n'
            'mod.clamp_value(v, 1, 2, "g.h")\n'
        )
        assert clamp_labels(source) == ["a.b", "c.d", "g.h"]


# ---- E. the clamp warnings name the keys a user wrote ------------------------------------


def warnings_of(caplog: pytest.LogCaptureFixture) -> str:
    return "\n".join(
        r.getMessage() for r in caplog.records if r.levelno >= logging.WARNING
    )


class TestTheClampWarningsNameTheKeysAUserWrote:
    def test_feedback_config(self, caplog: pytest.LogCaptureFixture) -> None:
        with caplog.at_level(logging.WARNING):
            server_config.FeedbackConfig(
                timeout=FEEDBACK_TIMEOUT_MIN - 1,
                auto_resubmit_timeout=AUTO_RESUBMIT_TIMEOUT_MIN - 1,
                resubmit_prompt="x",
                prompt_suffix="y",
            )
        text = warnings_of(caplog)
        assert f"feedback.backend_max_wait ({FEEDBACK_TIMEOUT_MIN - 1})" in text
        assert f"feedback.frontend_countdown ({AUTO_RESUBMIT_TIMEOUT_MIN - 1})" in text

    def test_web_ui_config(self, caplog: pytest.LogCaptureFixture) -> None:
        cls = server_config.WebUIConfig
        with caplog.at_level(logging.WARNING):
            cls(
                host="127.0.0.1",
                port=8080,
                timeout=cls.TIMEOUT_MAX + 1,
                max_retries=cls.MAX_RETRIES_MAX + 1,
                retry_delay=cls.RETRY_DELAY_MAX + 1,
            )
        text = warnings_of(caplog)
        assert f"web_ui.http_request_timeout ({cls.TIMEOUT_MAX + 1})" in text
        assert f"web_ui.http_max_retries ({cls.MAX_RETRIES_MAX + 1})" in text
        assert f"web_ui.http_retry_delay ({cls.RETRY_DELAY_MAX + 1})" in text

    def test_every_key_named_exists_in_the_template(
        self, caplog: pytest.LogCaptureFixture
    ) -> None:
        cls = server_config.WebUIConfig
        with caplog.at_level(logging.WARNING):
            server_config.FeedbackConfig(
                timeout=FEEDBACK_TIMEOUT_MIN - 1,
                auto_resubmit_timeout=AUTO_RESUBMIT_TIMEOUT_MIN - 1,
                resubmit_prompt="x",
                prompt_suffix="y",
            )
            cls(
                host="127.0.0.1",
                port=8080,
                timeout=cls.TIMEOUT_MAX + 1,
                max_retries=cls.MAX_RETRIES_MAX + 1,
                retry_delay=cls.RETRY_DELAY_MAX + 1,
            )
        named = re.findall(r"((?:feedback|web_ui)\.[a-z_]+) \(", warnings_of(caplog))
        assert len(named) == 5
        known = template()
        for label in named:
            section, _, key = label.partition(".")
            assert key in known[section], label
