"""A config file with wrong content logs one ERROR line, not a traceback.

A TOML syntax error, a repeated key and a file that is not UTF-8 are mistakes in the file.
The user fixes one line, so a traceback of 60 lines does not help. The ERROR line names the
file and the position, the traceback goes to DEBUG, and a WARNING says what the program does
next. An error that is not about the content (a file that the process cannot read) keeps its
traceback.
"""

from __future__ import annotations

import logging
from pathlib import Path
from typing import Any
from unittest.mock import patch

import pytest

from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.enhanced_logging import EnhancedLogger

ROOT = Path(__file__).resolve().parent.parent

CASES = {
    "syntax-error": b"[notification\nenabled = tru\n",
    "repeated-key": b"[web_ui]\nport = 18792\nport = 18793\n",
    "not-utf-8": b"[web_ui]\nport = \xff\xfe\n",
}


@pytest.fixture(params=sorted(CASES))
def broken(request: pytest.FixtureRequest, tmp_path: Path) -> Path:
    path = tmp_path / "config.toml"
    path.write_bytes(CASES[str(request.param)])
    return path


def load(path: Path, caplog: pytest.LogCaptureFixture) -> None:
    with caplog.at_level(logging.DEBUG, logger="ai_intervention_agent"):
        ConfigManager(str(path))


def of_level(caplog: pytest.LogCaptureFixture, level: int) -> list[logging.LogRecord]:
    return [record for record in caplog.records if record.levelno == level]


class TestAFileWithWrongContent:
    def test_one_error_line_names_the_file(
        self, broken: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        load(broken, caplog)

        errors = of_level(caplog, logging.ERROR)
        assert len(errors) == 1
        message = errors[0].getMessage()
        assert message.startswith("加载配置文件失败")
        assert str(broken) in message

    def test_the_error_line_has_no_traceback(
        self, broken: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        load(broken, caplog)

        (error,) = of_level(caplog, logging.ERROR)
        assert error.exc_info is None
        assert "Traceback" not in error.getMessage()

    def test_the_traceback_is_kept_at_debug(
        self, broken: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        load(broken, caplog)

        kept = [
            record
            for record in of_level(caplog, logging.DEBUG)
            if "加载配置文件失败的调用栈" in record.getMessage()
        ]
        assert len(kept) == 1
        assert kept[0].exc_info is not None

    def test_a_warning_says_what_the_program_does_next(
        self, broken: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        load(broken, caplog)

        said = [record.getMessage() for record in of_level(caplog, logging.WARNING)]
        assert any("先用默认配置运行" in line and "不会改写" in line for line in said)

    def test_the_file_stays_as_it_was(
        self, broken: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        before = broken.read_bytes()

        load(broken, caplog)

        assert broken.read_bytes() == before

    def test_the_program_runs_with_the_defaults(
        self, broken: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        with caplog.at_level(logging.DEBUG, logger="ai_intervention_agent"):
            manager = ConfigManager(str(broken))

        assert manager.get("web_ui.port") == 8080


class TestTheErrorLineOfASyntaxError:
    def test_it_has_the_position_that_tomlkit_reports(
        self, tmp_path: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(CASES["syntax-error"])

        load(path, caplog)

        (error,) = of_level(caplog, logging.ERROR)
        assert "line 1" in error.getMessage()


class TestAnErrorThatIsNotAboutTheContent:
    def test_a_file_that_cannot_be_read_keeps_its_traceback(
        self, tmp_path: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(b"[web_ui]\nport = 18792\n")
        manager = ConfigManager(str(path))
        caplog.clear()

        with (
            patch(
                "ai_intervention_agent.config_manager.open",
                side_effect=PermissionError("locked by another process"),
                create=True,
            ),
            caplog.at_level(logging.DEBUG, logger="ai_intervention_agent"),
        ):
            manager._load_config()

        (error,) = of_level(caplog, logging.ERROR)
        assert error.exc_info is not None
        assert "locked by another process" in error.getMessage()

    def test_it_does_not_say_that_the_file_is_left_alone(
        self, tmp_path: Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(b"[web_ui]\nport = 18792\n")
        manager = ConfigManager(str(path))
        caplog.clear()

        with (
            patch(
                "ai_intervention_agent.config_manager.open",
                side_effect=PermissionError("locked by another process"),
                create=True,
            ),
            caplog.at_level(logging.DEBUG, logger="ai_intervention_agent"),
        ):
            manager._load_config()

        said = [record.getMessage() for record in of_level(caplog, logging.WARNING)]
        assert not any("先用默认配置运行" in line for line in said)


Seen = tuple[int, str, dict[str, Any]]


@pytest.fixture
def seen(monkeypatch: pytest.MonkeyPatch) -> list[Seen]:
    """每条 ``EnhancedLogger`` 日志的 ``(级别, 文本, 参数)``。

    它五秒内不重复写同一条，级别也可能被调低，``caplog`` 里不一定找得到；这里在两者之前记下来。
    """
    lines: list[Seen] = []

    def record(
        self: EnhancedLogger, level: int, message: str, *args: Any, **kwargs: Any
    ) -> None:
        lines.append((level, EnhancedLogger._render(message, args), kwargs))

    monkeypatch.setattr(EnhancedLogger, "log", record)
    return lines


def said(lines: list[Seen], level: int, part: str) -> list[Seen]:
    return [line for line in lines if line[0] == level and part in line[1]]


class TestTheNetworkSecurityReadOfTheSameFile:
    def test_one_error_line_names_the_file_and_has_no_traceback(
        self, broken: Path, seen: list[Seen]
    ) -> None:
        manager = ConfigManager(str(broken))
        manager.invalidate_all_caches()
        del seen[:]

        manager.get_network_security_config()

        errors = said(seen, logging.ERROR, "读取 network_security 配置失败")
        assert len(errors) == 1
        assert str(broken) in errors[0][1]
        assert not errors[0][2].get("exc_info")

    def test_the_traceback_is_kept_at_debug(
        self, broken: Path, seen: list[Seen]
    ) -> None:
        manager = ConfigManager(str(broken))
        manager.invalidate_all_caches()
        del seen[:]

        manager.get_network_security_config()

        kept = said(seen, logging.DEBUG, "读取 network_security 配置失败的调用栈")
        assert len(kept) == 1
        assert isinstance(kept[0][2].get("exc_info"), BaseException)

    def test_a_file_that_cannot_be_read_keeps_its_traceback(
        self, tmp_path: Path, seen: list[Seen]
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(b"[web_ui]\nport = 18792\n")
        manager = ConfigManager(str(path))
        manager.invalidate_all_caches()
        del seen[:]

        with patch(
            "ai_intervention_agent.config_modules.network_security.open",
            side_effect=PermissionError("locked by another process"),
            create=True,
        ):
            manager.get_network_security_config()

        errors = said(seen, logging.ERROR, "读取 network_security 配置失败")
        assert len(errors) == 1
        assert isinstance(errors[0][2].get("exc_info"), PermissionError)
        assert not said(seen, logging.DEBUG, "调用栈")


class TestTheTroubleshootingGuideQuotesTheRealLines:
    """§23 of the guide quotes the log lines. The code must still write them."""

    QUOTED = (
        "加载配置文件失败",
        "先用默认配置运行，不会改写这个配置文件",
        "读取 network_security 配置失败",
    )

    @pytest.mark.parametrize(
        "guide", ["troubleshooting.md", "troubleshooting.zh-CN.md"]
    )
    def test_each_quoted_line_is_in_the_guide_and_in_the_code(self, guide: str) -> None:
        page = (ROOT / "docs" / guide).read_text(encoding="utf-8")
        section = page.split("## 23. ", 1)[1].split("\n## ", 1)[0]
        package = ROOT / "src" / "ai_intervention_agent"
        code = "".join(
            (package / name).read_text(encoding="utf-8")
            for name in ("config_manager.py", "config_modules/network_security.py")
        )

        for line in self.QUOTED:
            assert line in section, f"{guide} §23 does not quote {line!r}"
            assert line in code, f"the code does not write {line!r}"
