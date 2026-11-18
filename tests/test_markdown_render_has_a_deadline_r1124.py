"""Server-side Markdown rendering has a deadline.

``markdown`` takes quadratic or cubic time on some texts: with release 3.10.2, 5,000
backticks in a row do not finish in 20 s, and 20,000 ``[`` do not either. A render that cannot
be stopped holds the render lock, so every later render waits behind it. Texts that may be
slow render in a child process that is killed at a deadline. The caller shows the message as
plain text instead.

A new release can fix one of these texts. The tests of the deadline and of the failure path
therefore put a stand-in ``markdown`` module on the path of the child. One test uses the real
library on a slow text, and it skips when the installed release renders that text fast.
"""

from __future__ import annotations

import io
import json
import os
import subprocess
import sys
import threading
import time
import types
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import datetime
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import MagicMock, patch

import markdown
import pytest

from ai_intervention_agent import web_ui
from ai_intervention_agent import web_ui_markdown_sandbox as sandbox
from ai_intervention_agent.web_ui import WebFeedbackUI, _render_plain_text_fallback
from ai_intervention_agent.web_ui_markdown_sandbox import SandboxResult
from tests.conftest import put_stand_in_markdown

FALLBACK_OPEN = '<pre class="aiia-plain-prompt"><code>'
POSIX_ONLY = pytest.mark.skipif(os.name != "posix", reason="needs the resource module")

# 2,500 characters, no run of equal characters: this one goes to the child process
LONG = "word " * 500
# slow for releases 3.10.2 and 3.11.3 (20,000 characters take more than 20 s)
SLOW_FOR_THE_LIBRARY = "[" * 20_000


def _in_process(text: str) -> str:
    converter = markdown.Markdown(
        extensions=web_ui._MD_EXTENSIONS,
        extension_configs=web_ui._MD_EXTENSION_CONFIGS,
    )
    return str(converter.convert(text))


@pytest.fixture
def never_ending_library(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Every child renders with a ``markdown`` whose ``convert`` sleeps for two minutes."""
    put_stand_in_markdown(tmp_path, monkeypatch, "time.sleep(120)\nreturn ''")


@pytest.fixture
def raising_library(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Every child renders with a ``markdown`` whose ``convert`` raises ``RecursionError``."""
    put_stand_in_markdown(tmp_path, monkeypatch, "raise RecursionError('too deep')")


@pytest.fixture
def ui(monkeypatch: pytest.MonkeyPatch) -> WebFeedbackUI:
    """A render state with no Markdown instance and an empty cache."""
    instance = WebFeedbackUI(prompt="r1124", task_id="r1124", port=19924)
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    monkeypatch.setattr(instance, "md", None)
    monkeypatch.setattr(instance, "_md_cache", {})
    return instance


class _Gate:
    """Stands in for ``render_in_sandbox`` and waits until the test lets it finish."""

    def __init__(self, result: SandboxResult | None = None) -> None:
        self.calls: list[str] = []
        self.entered = threading.Event()
        self.release = threading.Event()
        self.running = 0
        self.max_running = 0
        self._result = result
        self._lock = threading.Lock()

    def __call__(
        self,
        text: str,
        extensions: list[str],
        extension_configs: dict[str, dict[str, Any]],
        timeout_s: float | None = None,
    ) -> SandboxResult:
        with self._lock:
            self.calls.append(text)
            self.running += 1
            self.max_running = max(self.max_running, self.running)
        self.entered.set()
        assert self.release.wait(10), "the test never released the stand-in"
        with self._lock:
            self.running -= 1
        return self._result or SandboxResult(f"<p>child {len(text)}</p>", "ok")


def _instant(result: SandboxResult) -> MagicMock:
    return MagicMock(return_value=result)


class TestWhichTextsGoToTheChild:
    def test_the_documented_values(self) -> None:
        assert sandbox.SANDBOX_MIN_CHARS == 2_000
        assert sandbox.SANDBOX_RUN_LENGTH == 64
        assert sandbox.SANDBOX_TIMEOUT_S == 5.0

    def test_an_empty_text_stays_in_process(self) -> None:
        assert sandbox.needs_sandbox("") is False

    @pytest.mark.parametrize(
        ("length", "expected"), [(1_999, False), (2_000, True), (2_001, True)]
    )
    def test_the_length_limit(self, length: int, expected: bool) -> None:
        assert sandbox.needs_sandbox(("word " * 500)[:length]) is expected

    @pytest.mark.parametrize("char", ["`", "[", "-", "x", "#", "\n", " ", "中"])
    def test_a_run_of_sixty_four_equal_characters_goes_to_the_child(
        self, char: str
    ) -> None:
        assert sandbox.needs_sandbox("a" + char * 63 + "b") is False
        assert sandbox.needs_sandbox("a" + char * 64 + "b") is True

    @pytest.mark.parametrize("where", ["start", "middle", "end"])
    def test_the_run_is_found_anywhere(self, where: str) -> None:
        run = "`" * 64
        text = {
            "start": run + " tail",
            "middle": "head " + run + " tail",
            "end": "head " + run,
        }[where]
        assert sandbox.needs_sandbox(text) is True

    def test_runs_that_are_cut_short_do_not_add_up(self) -> None:
        assert sandbox.needs_sandbox("a" * 63 + "b" + "a" * 63) is False
        assert sandbox.needs_sandbox(("`" * 63 + " ") * 30) is False

    def test_the_check_itself_stays_cheap_on_the_worst_short_text(self) -> None:
        # 63 equal characters then a different one, over and over: the most work for the regex
        text = ("a" * 63 + "b") * 31
        assert len(text) < sandbox.SANDBOX_MIN_CHARS
        started = time.process_time()
        for _ in range(20):
            assert sandbox.needs_sandbox(text) is False
        assert time.process_time() - started < 1.0

    @pytest.mark.parametrize(
        "text",
        ["[a" * 999, "![" * 999, "`a" * 999, "1. " * 600, ("`" * 63 + " ") * 31],
        ids=["brackets", "images", "code-spans", "ordered-list", "backtick-runs"],
    )
    def test_the_slowest_texts_that_stay_in_process_are_still_fast(
        self, text: str
    ) -> None:
        assert sandbox.needs_sandbox(text) is False
        started = time.process_time()
        try:
            _in_process(text)
        except RecursionError:
            pass
        assert time.process_time() - started < 2.0


CORPUS = {
    "headings-and-lists": "# Title\n\n"
    + "".join(f"- item {i} with **bold** and `code`\n" for i in range(120)),
    "table": "| a | b |\n|---|---|\n" + "| 1 | 2 |\n" * 200,
    "fenced-code": "```python\n" + "print('x')\n" * 200 + "```\n\ntext after\n",
    "footnotes-and-abbr": "A[^1] HTML\n\n[^1]: note\n\n*[HTML]: Hyper Text\n\n" + LONG,
    "raw-html-is-text": "<script>alert(1)</script> <b>x</b><br>y\n\n" + LONG,
    "cjk-and-emoji": "中文 ✓ 😀 **强调**\n\n" + "这是一段很长的中文。" * 300,
    "entities-and-escapes": "&amp; &lt; \\* \\[ [a](http://x) ![i](y.png)\n\n" + LONG,
    "a-long-run": "x" * 80 + "\n\nafter the run\n",
}


class TestTheChildRendersLikeTheParent:
    @pytest.mark.parametrize("name", sorted(CORPUS))
    def test_same_html(self, name: str) -> None:
        text = CORPUS[name]

        result = sandbox.render_in_sandbox(
            text, web_ui._MD_EXTENSIONS, web_ui._MD_EXTENSION_CONFIGS
        )

        assert result.reason == "ok"
        assert result.html == _in_process(text)

    def test_a_lone_surrogate_comes_back_unchanged(self) -> None:
        text = "a\ud800b " * 600

        result = sandbox.render_in_sandbox(
            text, web_ui._MD_EXTENSIONS, web_ui._MD_EXTENSION_CONFIGS
        )

        assert result.reason == "ok"
        assert result.html == _in_process(text)
        assert "\ud800" in (result.html or "")

    def test_the_settings_come_from_the_caller(self) -> None:
        # without the tables extension a table is a paragraph
        text = "| a | b |\n|---|---|\n| 1 | 2 |\n" + LONG

        plain = sandbox.render_in_sandbox(text, [], {})
        tables = sandbox.render_in_sandbox(text, ["tables"], {})

        assert plain.html is not None and "<table>" not in plain.html
        assert tables.html is not None and "<table>" in tables.html


class TestTheChildIsStopped:
    @pytest.mark.usefixtures("never_ending_library")
    def test_a_render_that_never_ends_is_killed_at_the_deadline(self) -> None:
        started = time.perf_counter()
        result = sandbox.render_in_sandbox(
            LONG,
            web_ui._MD_EXTENSIONS,
            web_ui._MD_EXTENSION_CONFIGS,
            timeout_s=0.5,
        )
        took = time.perf_counter() - started

        assert result == SandboxResult(None, "timeout")
        assert 0.5 <= took < 5.0

    def test_the_real_library_is_stopped_on_a_text_that_is_slow_for_it(self) -> None:
        result = sandbox.render_in_sandbox(
            SLOW_FOR_THE_LIBRARY,
            web_ui._MD_EXTENSIONS,
            web_ui._MD_EXTENSION_CONFIGS,
            timeout_s=0.5,
        )

        if result.reason == "ok":
            pytest.skip("this release of the library renders the text in under 0.5 s")
        assert result == SandboxResult(None, "timeout")

    @pytest.mark.usefixtures("never_ending_library")
    def test_the_killed_child_is_reaped(self, monkeypatch: pytest.MonkeyPatch) -> None:
        started: list[subprocess.Popen[bytes]] = []

        class Recording(subprocess.Popen):  # type: ignore[type-arg]
            def __init__(self, *args: Any, **kwargs: Any) -> None:
                super().__init__(*args, **kwargs)
                started.append(self)

        monkeypatch.setattr(subprocess, "Popen", Recording)

        sandbox.render_in_sandbox(
            LONG,
            web_ui._MD_EXTENSIONS,
            web_ui._MD_EXTENSION_CONFIGS,
            timeout_s=0.5,
        )

        assert len(started) == 1
        assert started[0].returncode is not None

    def test_the_default_deadline_is_the_module_constant(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        seen: list[float] = []

        def fake_run(*args: Any, **kwargs: Any) -> Any:
            seen.append(kwargs["timeout"])
            return subprocess.CompletedProcess(args, 0, b'{"html": "x"}', b"")

        monkeypatch.setattr(subprocess, "run", fake_run)
        monkeypatch.setattr(sandbox, "SANDBOX_TIMEOUT_S", 7.5)

        sandbox.render_in_sandbox("t", [], {})
        sandbox.render_in_sandbox("t", [], {}, timeout_s=1.25)

        assert seen == [7.5, 1.25]

    @pytest.mark.usefixtures("raising_library")
    def test_a_child_that_raises_is_reported_as_failed_with_the_error_name(
        self,
    ) -> None:
        result = sandbox.render_in_sandbox(
            LONG, web_ui._MD_EXTENSIONS, web_ui._MD_EXTENSION_CONFIGS
        )

        assert result == SandboxResult(None, "failed", "RecursionError")

    def test_a_child_that_cannot_start_is_unavailable(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        monkeypatch.setattr(sys, "executable", str(tmp_path / "no-such-python"))

        result = sandbox.render_in_sandbox("t", [], {})

        assert result == SandboxResult(None, "unavailable")

    def test_an_empty_executable_path_is_unavailable_without_starting_anything(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        started = MagicMock()
        monkeypatch.setattr(subprocess, "run", started)
        monkeypatch.setattr(sys, "executable", "")

        result = sandbox.render_in_sandbox("t", [], {})

        assert result == SandboxResult(None, "unavailable")
        started.assert_not_called()

    @pytest.mark.parametrize(
        "stdout",
        [b"<p>not json</p>", b"{}", b'{"html": 5}', b'{"html": null}', b"[]", b""],
    )
    def test_output_that_is_not_the_agreed_json_is_a_failure(
        self, monkeypatch: pytest.MonkeyPatch, stdout: bytes
    ) -> None:
        monkeypatch.setattr(
            subprocess,
            "run",
            lambda *a, **k: subprocess.CompletedProcess(a, 0, stdout, b""),
        )

        result = sandbox.render_in_sandbox("t", [], {})

        assert result == SandboxResult(None, "failed", "bad output")

    def test_a_non_zero_exit_is_a_failure_even_with_good_looking_output(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            subprocess,
            "run",
            lambda *a, **k: subprocess.CompletedProcess(
                a, 1, b'{"html": "<p>x</p>"}', b"MemoryError"
            ),
        )

        result = sandbox.render_in_sandbox("t", [], {})

        assert result == SandboxResult(None, "failed", "MemoryError")

    def test_the_error_name_in_the_result_is_cut_short(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            subprocess,
            "run",
            lambda *a, **k: subprocess.CompletedProcess(a, 1, b"", b"E" * 500),
        )

        result = sandbox.render_in_sandbox("t", [], {})

        assert result.detail == "E" * 80

    def test_whitespace_around_the_error_name_is_trimmed(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            subprocess,
            "run",
            lambda *a, **k: subprocess.CompletedProcess(a, 1, b"", b"  Boom\n"),
        )

        assert sandbox.render_in_sandbox("t", [], {}).detail == "Boom"

    def test_error_output_that_is_not_text_does_not_break_the_caller(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            subprocess,
            "run",
            lambda *a, **k: subprocess.CompletedProcess(a, 1, b"", b"\xff\xfeBoom"),
        )

        result = sandbox.render_in_sandbox("t", [], {})

        assert result.reason == "failed"
        assert result.detail.endswith("Boom")

    def test_a_markdown_py_in_the_working_directory_does_not_shadow_the_library(
        self, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
    ) -> None:
        (tmp_path / "markdown.py").write_text(
            "raise RuntimeError('shadowed')\n", encoding="utf-8"
        )
        monkeypatch.chdir(tmp_path)

        result = sandbox.render_in_sandbox(
            LONG, web_ui._MD_EXTENSIONS, web_ui._MD_EXTENSION_CONFIGS
        )

        assert result.reason == "ok"

    def test_the_child_starts_in_the_directory_that_holds_the_package(self) -> None:
        package = Path(sandbox.__file__).resolve().parent
        assert package.parent == sandbox._CHILD_CWD
        assert (sandbox._CHILD_CWD / "ai_intervention_agent").is_dir()

    def test_the_request_is_ascii_so_no_encoding_can_break_it(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        sent: list[bytes] = []

        def fake_run(*args: Any, **kwargs: Any) -> Any:
            sent.append(kwargs["input"])
            return subprocess.CompletedProcess(args, 0, b'{"html": "x"}', b"")

        monkeypatch.setattr(subprocess, "run", fake_run)

        sandbox.render_in_sandbox("中文 😀 \ud800", ["tables"], {"a": {"b": 1}})

        body = sent[0].decode("ascii")
        assert json.loads(body) == {
            "text": "中文 😀 \ud800",
            "extensions": ["tables"],
            "extension_configs": {"a": {"b": 1}},
        }

    def test_importing_the_module_does_not_import_markdown(self) -> None:
        # the parent never needs the library: the child imports it
        code = (
            "import sys; import ai_intervention_agent.web_ui_markdown_sandbox; "
            "print('markdown' in sys.modules)"
        )
        done = subprocess.run(
            [sys.executable, "-c", code],
            capture_output=True,
            text=True,
            check=True,
            cwd=sandbox._CHILD_CWD,
        )
        assert done.stdout.strip() == "False"


class TestTheChildMain:
    def _request(self, **override: Any) -> bytes:
        request: dict[str, Any] = {
            "text": "# hi\n\nsome *text*",
            "extensions": [],
            "extension_configs": {},
        }
        request.update(override)
        return json.dumps(request).encode("ascii")

    def test_it_writes_the_html_as_json(self) -> None:
        out = io.StringIO()

        code = sandbox.serve(io.BytesIO(self._request()), out)

        assert code == 0
        assert json.loads(out.getvalue()) == {
            "html": "<h1>hi</h1>\n<p>some <em>text</em></p>"
        }

    def test_the_output_is_ascii_whatever_the_text(self) -> None:
        out = io.StringIO()

        sandbox.serve(io.BytesIO(self._request(text="中文 😀")), out)

        assert out.getvalue().isascii()
        assert json.loads(out.getvalue())["html"] == "<p>中文 😀</p>"

    @pytest.mark.parametrize(
        ("stdin", "name"),
        [
            (b"not json", "JSONDecodeError"),
            (b"{}", "KeyError"),
            (b"[]", "TypeError"),
        ],
    )
    def test_any_error_is_a_clean_exit_that_names_only_the_error_class(
        self, capsys: pytest.CaptureFixture[str], stdin: bytes, name: str
    ) -> None:
        out = io.StringIO()

        code = sandbox.serve(io.BytesIO(stdin), out)

        assert code == 2
        assert out.getvalue() == ""
        assert capsys.readouterr().err == name

    def test_an_extension_that_does_not_load_is_a_clean_exit(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        out = io.StringIO()

        code = sandbox.serve(
            io.BytesIO(self._request(extensions=["no_such_extension_r1124"])), out
        )

        assert code == 2
        assert out.getvalue() == ""
        assert capsys.readouterr().err == "ModuleNotFoundError"

    def test_the_text_never_reaches_the_error_output(
        self, capsys: pytest.CaptureFixture[str]
    ) -> None:
        secret = "s3cr3t-prompt-text"

        sandbox.serve(
            io.BytesIO(
                self._request(text=secret, extensions=["no_such_extension_r1124"])
            ),
            io.StringIO(),
        )

        assert secret not in capsys.readouterr().err

    def test_an_interrupt_in_the_child_is_also_a_clean_exit(
        self, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
    ) -> None:
        # Ctrl-C in the terminal reaches the child too
        def interrupted(*args: Any, **kwargs: Any) -> Any:
            raise KeyboardInterrupt

        monkeypatch.setattr(markdown, "Markdown", interrupted)
        out = io.StringIO()

        code = sandbox.serve(io.BytesIO(self._request()), out)

        assert code == 2
        assert out.getvalue() == ""
        assert capsys.readouterr().err == "KeyboardInterrupt"

    def test_main_reads_standard_input_and_writes_standard_output(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        stdin = SimpleNamespace(buffer=io.BytesIO(self._request()))
        stdout = io.StringIO()
        monkeypatch.setattr(sys, "stdin", stdin)
        monkeypatch.setattr(sys, "stdout", stdout)
        limited = MagicMock()
        monkeypatch.setattr(sandbox, "_limit_resources", limited)

        code = sandbox.main()

        assert code == 0
        limited.assert_called_once_with()
        assert json.loads(stdout.getvalue())["html"].startswith("<h1>hi</h1>")


class TestTheChildLimitsItself:
    def _fake_resource(self, **names: int) -> tuple[types.SimpleNamespace, list[Any]]:
        calls: list[Any] = []
        fake = types.SimpleNamespace(
            setrlimit=lambda kind, pair: calls.append((kind, pair)), **names
        )
        return fake, calls

    def test_it_sets_cpu_memory_and_core_limits_and_lowers_its_priority(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        fake, calls = self._fake_resource(RLIMIT_CPU=1, RLIMIT_AS=2, RLIMIT_CORE=3)
        nices: list[int] = []
        monkeypatch.setitem(sys.modules, "resource", fake)
        monkeypatch.setattr(
            os, "nice", lambda inc: nices.append(inc) or 0, raising=False
        )

        sandbox._limit_resources()

        assert calls == [(1, (30, 30)), (2, (1 << 30, 1 << 30)), (3, (0, 0))]
        assert nices == [10]

    def test_a_limit_the_system_refuses_does_not_stop_the_others(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        attempts: list[int] = []

        def refuse(kind: int, pair: tuple[int, int]) -> None:
            attempts.append(kind)
            raise ValueError("current limit exceeds maximum allowed")

        fake = types.SimpleNamespace(
            RLIMIT_CPU=1, RLIMIT_AS=2, RLIMIT_CORE=3, setrlimit=refuse
        )
        nices: list[int] = []
        monkeypatch.setitem(sys.modules, "resource", fake)
        monkeypatch.setattr(
            os, "nice", lambda inc: nices.append(inc) or 0, raising=False
        )

        sandbox._limit_resources()

        assert attempts == [1, 2, 3]
        assert nices == [10]

    def test_an_os_error_from_a_limit_is_also_skipped(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        attempts: list[int] = []

        def refuse(kind: int, pair: tuple[int, int]) -> None:
            attempts.append(kind)
            raise OSError("no")

        fake = types.SimpleNamespace(
            RLIMIT_CPU=1, RLIMIT_AS=2, RLIMIT_CORE=3, setrlimit=refuse
        )
        monkeypatch.setitem(sys.modules, "resource", fake)

        sandbox._limit_resources()

        assert attempts == [1, 2, 3]

    def test_a_system_without_a_memory_limit_still_gets_the_cpu_limit(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        fake, calls = self._fake_resource(RLIMIT_CPU=1)
        monkeypatch.setitem(sys.modules, "resource", fake)

        sandbox._limit_resources()

        assert calls == [(1, (30, 30))]

    def test_a_system_without_a_core_limit_still_gets_the_others(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        fake, calls = self._fake_resource(RLIMIT_CPU=1, RLIMIT_AS=2)
        monkeypatch.setitem(sys.modules, "resource", fake)

        sandbox._limit_resources()

        assert calls == [(1, (30, 30)), (2, (1 << 30, 1 << 30))]

    def test_a_system_with_only_a_core_limit_still_gets_it(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        fake, calls = self._fake_resource(RLIMIT_CORE=3)
        monkeypatch.setitem(sys.modules, "resource", fake)

        sandbox._limit_resources()

        assert calls == [(3, (0, 0))]

    def test_a_system_without_a_cpu_limit_still_gets_the_memory_limit(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        fake, calls = self._fake_resource(RLIMIT_AS=2)
        monkeypatch.setitem(sys.modules, "resource", fake)

        sandbox._limit_resources()

        assert calls == [(2, (1 << 30, 1 << 30))]

    def test_a_system_without_the_resource_module_does_nothing(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        nices: list[int] = []
        monkeypatch.setitem(sys.modules, "resource", None)
        monkeypatch.setattr(
            os, "nice", lambda inc: nices.append(inc) or 0, raising=False
        )

        sandbox._limit_resources()

        assert nices == []

    def test_a_system_without_nice_does_not_fail(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        fake, _ = self._fake_resource(RLIMIT_CPU=1, RLIMIT_AS=2)
        monkeypatch.setitem(sys.modules, "resource", fake)
        monkeypatch.delattr(os, "nice", raising=False)

        sandbox._limit_resources()

    def test_a_refused_priority_change_does_not_fail(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        fake, _ = self._fake_resource(RLIMIT_CPU=1, RLIMIT_AS=2)
        monkeypatch.setitem(sys.modules, "resource", fake)

        def refuse(_: int) -> int:
            raise OSError("not permitted")

        monkeypatch.setattr(os, "nice", refuse, raising=False)

        sandbox._limit_resources()

    @POSIX_ONLY
    def test_a_real_child_has_thirty_seconds_of_cpu_and_no_core_file(self) -> None:
        code = (
            "import resource; "
            "import ai_intervention_agent.web_ui_markdown_sandbox as s; "
            "s._limit_resources(); "
            "print(*resource.getrlimit(resource.RLIMIT_CPU), "
            "*resource.getrlimit(resource.RLIMIT_CORE))"
        )

        done = subprocess.run(
            [sys.executable, "-c", code],
            capture_output=True,
            text=True,
            check=True,
            cwd=sandbox._CHILD_CWD,
        )

        assert done.stdout.split() == ["30", "30", "0", "0"]


class TestRenderMarkdownUsesTheChild:
    def test_a_short_text_renders_in_process(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        child = _instant(SandboxResult("<p>child</p>", "ok"))
        monkeypatch.setattr(sandbox, "render_in_sandbox", child)

        out = ui.render_markdown("# hello\n\n**bold**")

        assert out.startswith("<h1") and "<strong>bold</strong>" in out
        child.assert_not_called()
        assert ui.md is not None

    @pytest.mark.parametrize(
        "text",
        [LONG, "a " + "`" * 64 + " b", "x" * 80],
        ids=["long", "backtick-run", "x-run"],
    )
    def test_a_text_the_check_selects_goes_to_the_child(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch, text: str
    ) -> None:
        child = _instant(SandboxResult("<p>child</p>", "ok"))
        monkeypatch.setattr(sandbox, "render_in_sandbox", child)

        out = ui.render_markdown(text)

        assert out == "<p>child</p>"
        child.assert_called_once_with(
            text, web_ui._MD_EXTENSIONS, web_ui._MD_EXTENSION_CONFIGS
        )

    def test_the_parent_builds_no_markdown_instance_for_those_texts(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            sandbox, "render_in_sandbox", _instant(SandboxResult("<p>c</p>", "ok"))
        )

        ui.render_markdown(LONG)

        assert ui.md is None

    def test_a_message_over_the_hard_limit_never_reaches_the_child(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        child = _instant(SandboxResult("<p>child</p>", "ok"))
        monkeypatch.setattr(sandbox, "render_in_sandbox", child)

        out = ui.render_markdown("word " * 50_000)

        assert out.startswith(FALLBACK_OPEN)
        child.assert_not_called()

    def test_the_child_html_is_what_a_real_render_gives(
        self, ui: WebFeedbackUI
    ) -> None:
        text = CORPUS["headings-and-lists"]
        assert sandbox.needs_sandbox(text)

        assert ui.render_markdown(text) == _in_process(text)

    def test_a_good_result_is_cached(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        child = _instant(SandboxResult("<p>child</p>", "ok"))
        monkeypatch.setattr(sandbox, "render_in_sandbox", child)

        first = ui.render_markdown(LONG)
        second = ui.render_markdown(LONG)

        assert first is second
        assert child.call_count == 1
        assert ui._md_cache == {LONG: "<p>child</p>"}

    @pytest.mark.parametrize(
        "result",
        [
            SandboxResult(None, "timeout"),
            SandboxResult(None, "failed", "RecursionError"),
        ],
        ids=["timeout", "failed"],
    )
    def test_a_timeout_or_failure_shows_plain_text_and_is_cached(
        self,
        ui: WebFeedbackUI,
        monkeypatch: pytest.MonkeyPatch,
        result: SandboxResult,
    ) -> None:
        child = _instant(result)
        monkeypatch.setattr(sandbox, "render_in_sandbox", child)

        first = ui.render_markdown(LONG)
        second = ui.render_markdown(LONG)

        assert first == _render_plain_text_fallback(LONG)
        assert second == first
        assert child.call_count == 1

    def test_a_child_that_cannot_start_is_not_cached(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        child = _instant(SandboxResult(None, "unavailable"))
        monkeypatch.setattr(sandbox, "render_in_sandbox", child)

        first = ui.render_markdown(LONG)
        child.return_value = SandboxResult("<p>now it works</p>", "ok")
        second = ui.render_markdown(LONG)

        assert first == _render_plain_text_fallback(LONG)
        assert second == "<p>now it works</p>"
        assert child.call_count == 2

    def test_the_cache_keeps_its_capacity_with_child_results(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            sandbox,
            "render_in_sandbox",
            lambda text, *a, **k: SandboxResult(f"<p>{text[:6]}</p>", "ok"),
        )
        texts = [f"{n:04d} " + "word " * 500 for n in range(ui._md_cache_capacity + 4)]

        for text in texts:
            ui.render_markdown(text)

        assert len(ui._md_cache) == ui._md_cache_capacity
        assert list(ui._md_cache) == texts[-ui._md_cache_capacity :]

    def test_a_cache_hit_moves_the_text_to_the_newest_place(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            sandbox,
            "render_in_sandbox",
            lambda text, *a, **k: SandboxResult("<p>c</p>", "ok"),
        )
        first, second = "a " + LONG, "b " + LONG

        ui.render_markdown(first)
        ui.render_markdown(second)
        ui.render_markdown(first)

        assert list(ui._md_cache) == [second, first]


class TestTheLogLine:
    def _warning_for(
        self,
        ui: WebFeedbackUI,
        monkeypatch: pytest.MonkeyPatch,
        result: SandboxResult,
        text: str,
    ) -> str:
        monkeypatch.setattr(sandbox, "render_in_sandbox", _instant(result))
        with patch.object(web_ui.logger, "warning") as warning:
            ui.render_markdown(text)
        assert warning.call_count == 1
        return str(warning.call_args.args[0])

    def test_a_timeout_names_the_length_and_the_deadline(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        line = self._warning_for(ui, monkeypatch, SandboxResult(None, "timeout"), LONG)

        assert str(len(LONG)) in line
        assert "5 秒" in line
        assert "纯文本" in line

    def test_a_failure_names_the_error_class(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        line = self._warning_for(
            ui, monkeypatch, SandboxResult(None, "failed", "RecursionError"), LONG
        )

        assert "渲染出错" in line
        assert "（RecursionError）" in line

    def test_a_child_that_cannot_start_says_so(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        line = self._warning_for(
            ui, monkeypatch, SandboxResult(None, "unavailable"), LONG
        )

        assert "子进程启动失败" in line
        assert "（" not in line

    def test_the_message_text_is_never_in_the_log(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        secret = "s3cr3t-prompt-text"

        line = self._warning_for(
            ui, monkeypatch, SandboxResult(None, "timeout"), secret + " " + LONG
        )

        assert secret not in line

    def test_a_good_result_logs_nothing(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(
            sandbox, "render_in_sandbox", _instant(SandboxResult("<p>c</p>", "ok"))
        )
        with patch.object(web_ui.logger, "warning") as warning:
            ui.render_markdown(LONG)

        warning.assert_not_called()

    def test_the_deadline_in_the_line_follows_the_constant(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(sandbox, "SANDBOX_TIMEOUT_S", 2.5)

        line = self._warning_for(ui, monkeypatch, SandboxResult(None, "timeout"), LONG)

        assert "2.5 秒" in line


@pytest.fixture
def gate(monkeypatch: pytest.MonkeyPatch) -> Iterator[_Gate]:
    """A stand-in child that waits until the test releases it, and lets go at the end."""
    stand_in = _Gate()
    monkeypatch.setattr(sandbox, "render_in_sandbox", stand_in)
    yield stand_in
    stand_in.release.set()


class TestNobodyWaitsForASlowRender:
    def _in_thread(self, work: Any) -> tuple[threading.Thread, list[Any]]:
        results: list[Any] = []
        worker = threading.Thread(target=lambda: results.append(work()), daemon=True)
        worker.start()
        return worker, results

    def test_a_short_text_renders_while_a_child_is_running(
        self, ui: WebFeedbackUI, gate: _Gate
    ) -> None:
        slow, _ = self._in_thread(lambda: ui.render_markdown(LONG))
        assert gate.entered.wait(5)

        quick, results = self._in_thread(lambda: ui.render_markdown("# short"))
        quick.join(timeout=5)
        finished = not quick.is_alive()
        gate.release.set()
        slow.join(timeout=5)

        assert finished, "a short message waited behind a child render"
        assert results == [_in_process("# short")]

    def test_a_cached_message_comes_back_while_a_child_is_running(
        self, ui: WebFeedbackUI, gate: _Gate
    ) -> None:
        ui.render_markdown("# cached")
        slow, _ = self._in_thread(lambda: ui.render_markdown(LONG))
        assert gate.entered.wait(5)

        quick, results = self._in_thread(lambda: ui.render_markdown("# cached"))
        quick.join(timeout=5)
        finished = not quick.is_alive()
        gate.release.set()
        slow.join(timeout=5)

        assert finished
        assert results and results[0].startswith("<h1")

    def test_two_callers_with_the_same_long_text_start_one_child(
        self, ui: WebFeedbackUI, gate: _Gate
    ) -> None:
        first, first_results = self._in_thread(lambda: ui.render_markdown(LONG))
        assert gate.entered.wait(5)
        second, second_results = self._in_thread(lambda: ui.render_markdown(LONG))
        time.sleep(0.2)

        gate.release.set()
        first.join(timeout=5)
        second.join(timeout=5)

        assert not first.is_alive() and not second.is_alive()
        assert first_results == second_results == [f"<p>child {len(LONG)}</p>"]
        assert gate.calls == [LONG]

    def test_children_for_different_texts_run_one_at_a_time(
        self, ui: WebFeedbackUI, gate: _Gate
    ) -> None:
        first, _ = self._in_thread(lambda: ui.render_markdown("a " + LONG))
        assert gate.entered.wait(5)
        second, _ = self._in_thread(lambda: ui.render_markdown("b " + LONG))
        time.sleep(0.3)
        running_while_waiting = gate.running

        gate.release.set()
        first.join(timeout=5)
        second.join(timeout=5)

        assert running_while_waiting == 1
        assert gate.max_running == 1
        assert len(gate.calls) == 2


@contextmanager
def _queue_with(prompt: str) -> Iterator[MagicMock]:
    task = SimpleNamespace(
        task_id="r1124-task",
        status="active",
        prompt=prompt,
        predefined_options=[],
        predefined_options_defaults=[],
        auto_resubmit_timeout=120,
        created_at=datetime(2026, 1, 1),
        get_remaining_time=lambda: 100,
    )
    queue = MagicMock()
    queue.get_active_task.return_value = task
    with patch("ai_intervention_agent.web_ui.get_task_queue", return_value=queue):
        yield queue


class TestThroughTheRoute:
    @pytest.mark.usefixtures("never_ending_library")
    def test_a_message_that_never_renders_still_gets_an_answer(
        self, ui: WebFeedbackUI, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(sandbox, "SANDBOX_TIMEOUT_S", 0.5)
        real = sandbox.render_in_sandbox
        child = MagicMock(wraps=real)
        monkeypatch.setattr(sandbox, "render_in_sandbox", child)

        with _queue_with(LONG):
            started = time.perf_counter()
            first = ui.app.test_client().get(
                "/api/config", environ_base={"REMOTE_ADDR": "127.0.0.1"}
            )
            first_took = time.perf_counter() - started
            started = time.perf_counter()
            second = ui.app.test_client().get(
                "/api/config", environ_base={"REMOTE_ADDR": "127.0.0.1"}
            )
            second_took = time.perf_counter() - started

        body = first.get_json()
        assert first.status_code == 200 and second.status_code == 200
        assert body["prompt"] == LONG
        assert body["prompt_html"] == _render_plain_text_fallback(LONG)
        assert second.get_json()["prompt_html"] == body["prompt_html"]
        assert first_took < 5.0
        assert second_took < 0.5
        assert child.call_count == 1
        assert ui.md is None

    def test_an_ordinary_long_message_comes_back_rendered(
        self, ui: WebFeedbackUI
    ) -> None:
        prompt = CORPUS["headings-and-lists"]

        with _queue_with(prompt):
            resp = ui.app.test_client().get(
                "/api/config", environ_base={"REMOTE_ADDR": "127.0.0.1"}
            )

        body = resp.get_json()
        assert resp.status_code == 200
        assert body["prompt_html"] == _in_process(prompt)
        assert body["prompt_html"].startswith("<h1")
