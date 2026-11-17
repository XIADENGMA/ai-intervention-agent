"""Facts that the docs state about the running code stay true.

A read-through of the docs against the code found statements that the code did not back: a
middleware chain of four where six run, the limits of the loop fields, the job order of the
release workflow, what a bad environment value does, the folders the skill picker scans, what
the language variable changes, which module sends the notifications, the lazy-import flags,
where the dev-mode marker file sits, the type of an uploaded image, when a failed call gives up,
which routes take the API token, the steps of the release build job, the log level of a failed
notification, where the task snapshot sits, the toast constants, how to run the extension from
source, what the Makefile targets run, what the benchmark script measures, when the changelog
freshness check fails, what the Dependabot groups hold, when `notification.debug` applies,
what the rows of the contributor guide say that the tests check, which channels
send a notification, the cold-start budgets, and what the dependency audit gate does.
Each test below reads the value from the code (or from the workflow) and checks that the docs
say the same thing, in both languages.
"""

from __future__ import annotations

import ast
import base64
import importlib.util
import json
import os
import re
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
DOCS = REPO_ROOT / "docs"
SRC = REPO_ROOT / "src" / "ai_intervention_agent"
WORKFLOWS = REPO_ROOT / ".github" / "workflows"
LANGUAGE_VARIABLE = "AI_INTERVENTION_AGENT_WEB_UI_LANGUAGE"


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _section(text: str, start: str, end: str) -> str:
    """The text from the line that starts with ``start`` up to the next line that starts with ``end``."""
    after = text.split(start, 1)
    assert len(after) == 2, f"no line starts with {start!r}"
    return re.split(rf"^{re.escape(end)}", after[1], maxsplit=1, flags=re.M)[0]


@pytest.fixture(scope="module")
def live_middleware() -> list[str]:
    """Class names of the middleware that the server runs, read in a fresh process."""
    code = (
        "from ai_intervention_agent.server import mcp\n"
        "print('\\n'.join(type(m).__name__ for m in mcp.middleware))\n"
    )
    env = {**os.environ, "PYTHONPATH": str(REPO_ROOT / "src")}
    done = subprocess.run(
        [sys.executable, "-W", "ignore", "-c", code],
        env=env,
        capture_output=True,
        text=True,
        timeout=120,
        check=True,
    )
    names = done.stdout.split()
    assert names, done.stderr
    return names


class TestTheMiddlewareChain:
    @pytest.mark.parametrize(
        ("doc", "heading"),
        [
            ("api/index.md", "## Production-grade middleware"),
            ("api.zh-CN/index.md", "## 生产级中间件"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_api_index_names_every_stage_in_order(
        self, live_middleware: list[str], doc: str, heading: str
    ) -> None:
        section = _section(_read(DOCS / doc), heading, "## ")
        stages = [name.removesuffix("Middleware") for name in live_middleware]
        positions = [section.find(f"`{stage}`") for stage in stages]
        assert -1 not in positions, f"{doc} does not name every stage of {stages}"
        assert positions == sorted(positions), f"{doc} names {stages} out of order"

    @pytest.mark.parametrize(
        "doc", ["mcp_tools.md", "mcp_tools.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_mcp_tools_page_names_every_class_in_order(
        self, live_middleware: list[str], doc: str
    ) -> None:
        line = next(
            ln
            for ln in _read(DOCS / doc).splitlines()
            if "ErrorHandlingMiddleware" in ln
        )
        positions = [line.find(f"`{name}`") for name in live_middleware]
        assert -1 not in positions, (
            f"{doc} does not name every class of {live_middleware}"
        )
        assert positions == sorted(positions), (
            f"{doc} names {live_middleware} out of order"
        )


class TestTheTaskLimits:
    @pytest.mark.parametrize(
        "doc", ["architecture.md", "architecture.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_parameter_table_states_the_loop_field_limits(self, doc: str) -> None:
        from ai_intervention_agent.task_constants import (
            HEADER_LABEL_MAX_LENGTH,
            LOOP_ID_MAX_LENGTH,
            LOOP_LABEL_MAX_LENGTH,
            LOOP_TEXT_MAX_LENGTH,
        )

        text = _read(DOCS / doc)
        loop_row = next(
            ln for ln in text.splitlines() if "`loop_id`" in ln and ln.startswith("|")
        )
        assert f"`loop_id` {LOOP_ID_MAX_LENGTH}" in loop_row
        assert str(LOOP_LABEL_MAX_LENGTH) in loop_row
        assert str(LOOP_TEXT_MAX_LENGTH) in loop_row
        header_row = next(
            ln
            for ln in text.splitlines()
            if "`header_label`" in ln and ln.startswith("|")
        )
        assert str(HEADER_LABEL_MAX_LENGTH) in header_row

    @pytest.mark.parametrize(
        ("doc", "typing_said", "manual_said"),
        [
            (
                "architecture.md",
                "up to {typing} extensions",
                "manual quota of {manual}",
            ),
            ("architecture.zh-CN.md", "最多延长 {typing} 次", "{manual} 次手动配额"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_typing_hold_text_states_both_quotas(
        self, doc: str, typing_said: str, manual_said: str
    ) -> None:
        from ai_intervention_agent.web_ui_routes.task import (
            COUNTDOWN_EXTENDS_MAX,
            COUNTDOWN_TYPING_EXTENDS_MAX,
        )

        text = _read(DOCS / doc)
        assert typing_said.format(typing=COUNTDOWN_TYPING_EXTENDS_MAX) in text
        assert manual_said.format(manual=COUNTDOWN_EXTENDS_MAX) in text


class TestTheEnvironmentOverrides:
    def test_an_unsupported_language_falls_back_to_auto(self) -> None:
        """The docs say so; the config object is where it happens."""
        from ai_intervention_agent.server_config import WebUIConfig

        config = WebUIConfig(host="127.0.0.1", port=8080, language="klingon")
        assert config.language == "auto"

    @pytest.mark.parametrize(
        ("doc", "heading", "end", "said"),
        [
            (
                "configuration.md",
                "### Environment-variable overrides",
                "#### Example",
                "falls back to `auto`",
            ),
            (
                "configuration.zh-CN.md",
                "### 环境变量覆盖",
                "#### 示例",
                "回退到 `auto`",
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_docs_do_not_promise_the_file_value_for_every_bad_value(
        self, doc: str, heading: str, end: str, said: str
    ) -> None:
        section = _section(_read(DOCS / doc), heading, end)
        assert said in section

    def test_a_variable_still_applies_when_the_settings_load_again(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """The override is not a one-time step at start: every load of the settings applies it."""
        from ai_intervention_agent import service_manager

        monkeypatch.setenv("AI_INTERVENTION_AGENT_WEB_UI_PORT", "18123")
        try:
            for _load in range(3):
                service_manager.invalidate_web_ui_config_cache()
                merged, _timeout = service_manager.get_web_ui_config()
                assert merged.port == 18123
        finally:
            service_manager.invalidate_web_ui_config_cache()

    @pytest.mark.parametrize(
        ("doc", "heading", "end", "said", "stale"),
        [
            (
                "configuration.md",
                "### Environment-variable overrides",
                "#### Example",
                "for as long as the process runs",
                "At startup these env vars",
            ),
            (
                "configuration.zh-CN.md",
                "### 环境变量覆盖",
                "#### 示例",
                "进程运行期间一直有效",
                "一次性覆盖",
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_docs_say_the_override_lasts_while_the_process_runs(
        self, doc: str, heading: str, end: str, said: str, stale: str
    ) -> None:
        section = _section(_read(DOCS / doc), heading, end)
        assert said in section
        assert stale not in section


class TestTheVariablesThatMarkAnInstalledRuntime:
    @pytest.mark.parametrize(
        "doc", ["configuration.md", "configuration.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_docs_name_every_variable_the_code_checks(self, doc: str) -> None:
        source = _read(SRC / "config_manager.py")
        loop = re.search(r"for env_name in \(([^)]*)\):", source)
        assert loop, "the code no longer loops over a tuple of variable names"
        names = re.findall(r'"([A-Z][A-Z_]+)"', loop.group(1))
        assert len(names) >= 5, names
        text = _read(DOCS / doc)
        window = text[text.index(f"`{names[0]}`") :][:300]
        assert [name for name in names if f"`{name}`" not in window] == []


class TestTheLanguageVariable:
    """The variable reaches the push titles and ``--print-config``. The page ignores it."""

    def test_the_variable_changes_the_push_title_but_not_the_page(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        from ai_intervention_agent import i18n, server_feedback, service_manager
        from ai_intervention_agent.config_manager import get_config
        from ai_intervention_agent.web_ui import WebFeedbackUI

        get_config().update_section("web_ui", {"language": "en"})
        monkeypatch.setenv(LANGUAGE_VARIABLE, "zh-CN")
        service_manager.invalidate_web_ui_config_cache()
        try:
            merged, _timeout = service_manager.get_web_ui_config()
            title = server_feedback._new_request_title(merged)
            ui = WebFeedbackUI(prompt="", task_id="language-variable", port=19604)
            page = ui._get_template_context()
        finally:
            service_manager.invalidate_web_ui_config_cache()

        assert merged.language == "zh-CN"
        assert title == i18n.get_locale_message("notify.newRequestTitle", "zh-CN")
        assert title != i18n.get_locale_message("notify.newRequestTitle", "en")
        assert page["language"] == "en"

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            ("configuration.md", ("push titles", "does not read it")),
            ("configuration.zh-CN.md", ("推送标题", "不读这个变量")),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_configuration_guide_says_what_it_changes(
        self, doc: str, said: tuple[str, ...]
    ) -> None:
        rows = [
            line
            for line in _read(DOCS / doc).splitlines()
            if line.startswith(f"| `{LANGUAGE_VARIABLE}`")
        ]
        assert len(rows) == 1, rows
        for phrase in said:
            assert phrase in rows[0], f"{doc} does not say {phrase!r}"

    @pytest.mark.parametrize(
        ("readme", "said"),
        [
            ("README.md", "language of the push titles"),
            ("README.zh-CN.md", "推送标题的语言"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_readme_example_says_what_it_changes(
        self, readme: str, said: str
    ) -> None:
        lines = [
            line
            for line in _read(REPO_ROOT / readme).splitlines()
            if f"export {LANGUAGE_VARIABLE}=" in line
        ]
        assert len(lines) == 1, lines
        assert said in lines[0]

    def test_the_help_text_says_what_it_changes(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        from ai_intervention_agent.server import _build_arg_parser

        monkeypatch.setenv("COLUMNS", "200")
        text = " ".join(_build_arg_parser().format_help().split())
        assert f"{LANGUAGE_VARIABLE} sets the language of the push titles" in text
        assert "Set the host and port with" in text


class TestTheDevModeRule:
    def test_the_pyproject_file_must_sit_two_directories_above_the_module(
        self, tmp_path: Path
    ) -> None:
        """``server.py`` is next to the module. ``pyproject.toml`` is in the repo root."""
        from ai_intervention_agent.config_manager import _looks_like_repo_checkout

        module_dir = tmp_path / "src" / "ai_intervention_agent"
        module_dir.mkdir(parents=True)
        (module_dir / "server.py").write_text("", encoding="utf-8")

        beside_the_module = module_dir / "pyproject.toml"
        beside_the_module.write_text("", encoding="utf-8")
        assert not _looks_like_repo_checkout(module_dir)

        beside_the_module.unlink()
        (tmp_path / "pyproject.toml").write_text("", encoding="utf-8")
        assert _looks_like_repo_checkout(module_dir)

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            ("configuration.md", "`pyproject.toml` two directories above it"),
            ("configuration.zh-CN.md", "`pyproject.toml` 在它上两级"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_configuration_guide_says_so(self, doc: str, said: str) -> None:
        assert said in _read(DOCS / doc)


class TestTheArchitectureDiagram:
    def test_the_task_queue_does_not_call_the_notification_manager(self) -> None:
        source = _read(SRC / "task_queue.py")
        assert "notification_manager" not in source
        assert "send_notification" not in source

    def test_the_mcp_server_sends_the_new_task_notification(self) -> None:
        source = _read(SRC / "server_feedback.py")
        assert "_dispatch_new_task_notification" in source
        assert "notification_manager.send_notification(" in source

    @pytest.mark.parametrize(
        "doc", ["architecture.md", "architecture.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_diagram_draws_the_notification_edge_from_the_mcp_server(
        self, doc: str
    ) -> None:
        """``B1`` is the MCP server, ``B3`` the task queue, ``B4`` the notification manager."""
        callers = re.findall(r"^\s*(\w+) -- .*--> B4\s*$", _read(DOCS / doc), re.M)
        assert callers == ["B1"], callers

    def test_only_bark_and_the_system_notification_leave_the_process(self) -> None:
        from ai_intervention_agent.notification_manager import (
            _SENDING_TYPES as sending_types,
        )
        from ai_intervention_agent.notification_manager import NotificationType

        assert sending_types == {NotificationType.BARK, NotificationType.SYSTEM}

    @pytest.mark.parametrize(
        "key", ["web_notification_data", "sound_notification_data"]
    )
    def test_nothing_reads_what_the_web_and_sound_channels_write(
        self, key: str
    ) -> None:
        """The page shows its own notification and plays its own sound: the server only writes the key."""
        write = f'metadata["{key}"] = '
        read = re.compile(
            rf"""\.get\(\s*["']{key}["']|\[\s*["']{key}["']\s*\](?!\s*=)|\.{key}\b"""
        )
        writes = 0
        reads: list[str] = []
        for path in SRC.rglob("*"):
            if path.suffix not in {".py", ".js", ".html"} or not path.is_file():
                continue
            for number, line in enumerate(_read(path).splitlines(), 1):
                writes += write in line
                if line.lstrip().startswith(('"""', "#", "//")):
                    continue
                if read.search(line):
                    reads.append(f"{path.name}:{number}: {line.strip()}")
        assert writes == 1
        assert reads == []

    @pytest.mark.parametrize(
        "doc", ["architecture.md", "architecture.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_diagram_names_only_the_channels_that_send(self, doc: str) -> None:
        """``B4`` sends the system notification (``E2``) and the Bark push (``E3``)."""
        text = _read(DOCS / doc)
        node = re.search(r"B4\[(.*?)\]", text)
        assert node is not None
        assert "Bark" in node.group(1)
        assert not re.search(r"browser|浏览器|sound|声音", node.group(1), re.I)
        edges = re.findall(r"^\s*B4 -- (.*?) --> (\w+)\s*$", text, re.M)
        assert [target for _, target in edges] == ["E2", "E3"]
        assert "Web Notification API" not in text
        assert "E2[OS<br/>" in text

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            (
                "architecture.md",
                "the MCP server itself sends the system notification and the Bark push",
            ),
            (
                "architecture.zh-CN.md",
                "MCP server 自己通过通知管理器发出系统通知和 Bark 推送",
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_text_says_who_sends_what(self, doc: str, said: str) -> None:
        assert said in " ".join(_read(DOCS / doc).split())

    @pytest.mark.parametrize(
        "doc", ["architecture.md", "architecture.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_agent_gets_a_tool_result_and_no_sse_event(self, doc: str) -> None:
        """The SSE stream goes to the pages and to the MCP server; the agent reads the tool result."""
        assert "->>Agent: SSE" not in _read(DOCS / doc)

    @pytest.mark.parametrize(
        "doc", ["architecture.md", "architecture.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_options_are_checkboxes_and_not_chips(self, doc: str) -> None:
        assert 'checkbox.type = "checkbox"' in _read(
            SRC / "static" / "js" / "multi_task.js"
        )
        assert not re.search(r"\bchips?\b", _read(DOCS / doc), re.I)

    def test_no_diagram_line_holds_a_semicolon(self) -> None:
        """Mermaid ends a statement at ``;``. The rest of the line is a parse error, and no diagram shows."""
        blocks = 0
        found: list[str] = []
        for path in sorted(DOCS.rglob("*.md")):
            for block in re.findall(r"```mermaid\n(.*?)```", _read(path), re.S):
                blocks += 1
                found += [
                    f"{path.name}: {line.strip()}"
                    for line in block.splitlines()
                    if ";" in line
                ]
        assert blocks >= 8
        assert found == []

    @pytest.mark.parametrize(
        "doc", ["architecture.md", "architecture.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_page_has_no_yes_no_buttons(self, doc: str) -> None:
        for path in SRC.rglob("*"):
            if path.is_file() and path.suffix in {".py", ".js", ".html", ".json"}:
                assert "yesno" not in _read(path).lower(), path
        assert not re.search(r"yes\s*/\s*no|是\s*/\s*否", _read(DOCS / doc), re.I)


class TestTheLazyImportExamples:
    @pytest.mark.parametrize(
        "doc", ["performance.md", "performance.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_docs_name_gates_that_exist_and_no_flag_that_does_not(
        self, doc: str
    ) -> None:
        from ai_intervention_agent import notification_providers
        from ai_intervention_agent.web_ui_routes import notification as routes

        text = _read(DOCS / doc)
        assert hasattr(notification_providers, "_LazyHttpx")
        assert "`_LazyHttpx`" in text
        assert hasattr(routes, "NOTIFICATION_AVAILABLE")
        assert "`NOTIFICATION_AVAILABLE`" in text
        # No ``_HAS_*`` flag exists in the code.
        assert "_HAS_" not in text


class TestTheSkillPicker:
    @pytest.mark.parametrize(
        ("doc", "marker"),
        [
            ("configuration.md", "**Slash picker**"),
            ("configuration.zh-CN.md", "**`/` 选择器**"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_docs_name_every_root_that_auto_scans(
        self, doc: str, marker: str
    ) -> None:
        from ai_intervention_agent import skill_catalog

        roots = {where.split("/", 1)[0] for _, where in skill_catalog._AUTO_LOCATIONS}
        paragraph = _read(DOCS / doc).split(marker, 1)[1].split("\n\n", 1)[0]
        missing = sorted(root for root in roots if f"`{root}`" not in paragraph)
        assert not missing, (
            f'{doc} does not name {missing}, which skill_dirs = ["auto"] scans'
        )


class TestTheConfigFileMigration:
    def test_a_json_file_named_by_the_env_var_is_migrated(self, tmp_path: Path) -> None:
        """The migration docs say the env var does not switch the migration off."""
        old = tmp_path / "config.json"
        old.write_text('{"web_ui": {"port": 9123}}\n', encoding="utf-8")
        code = (
            "import ai_intervention_agent.config_manager as c\n"
            "print(c.config_manager.config_file)\n"
        )
        env = {
            **os.environ,
            "AI_INTERVENTION_AGENT_CONFIG_FILE": str(old),
            "PYTHONPATH": str(REPO_ROOT / "src"),
        }
        done = subprocess.run(
            [sys.executable, "-W", "ignore", "-c", code],
            cwd=tmp_path,
            env=env,
            capture_output=True,
            text=True,
            timeout=120,
            check=True,
        )
        assert done.stdout.strip().endswith(str(tmp_path / "config.toml")), done.stdout
        assert (tmp_path / "config.toml").is_file()
        assert (tmp_path / "config.json.bak").is_file()
        assert not old.exists()

    @pytest.mark.parametrize(
        ("doc", "heading"),
        [
            ("configuration.md", "### Auto-migration"),
            ("configuration.zh-CN.md", "### 自动迁移"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_docs_say_the_env_var_path_is_migrated_too(
        self, doc: str, heading: str
    ) -> None:
        section = _section(_read(DOCS / doc), heading, "### ")
        assert "AI_INTERVENTION_AGENT_CONFIG_FILE" in section


def _needs(job: str) -> str:
    """The job that ``job`` waits for in ``release.yml``."""
    text = _read(WORKFLOWS / "release.yml")
    block = re.search(
        rf"^  {re.escape(job)}:\n(.*?)(?=^  [a-z][\w-]*:\n|\Z)", text, re.S | re.M
    )
    assert block, f"release.yml has no job {job!r}"
    needs = re.search(r"^    needs: *(.+?) *$", block.group(1), re.M)
    assert needs, f"job {job!r} has no needs:"
    return needs.group(1)


class TestTheReleaseWorkflow:
    def test_the_jobs_wait_for_the_jobs_the_recovery_page_names(self) -> None:
        assert _needs("publish") == "build"
        assert _needs("open-vsx") == "build"
        assert _needs("github-release") == "publish"

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            ("release-recovery.md", "does not wait for Open VSX"),
            ("release-recovery.zh-CN.md", "不等 Open VSX"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_recovery_page_says_the_release_job_does_not_wait_for_open_vsx(
        self, doc: str, said: str
    ) -> None:
        assert said in _read(DOCS / doc)

    def test_the_tests_workflow_does_not_run_on_a_tag_push(self) -> None:
        trigger = _read(WORKFLOWS / "test.yml").split("\njobs:", 1)[0]
        assert not re.search(r"^\s+tags:", trigger, re.M)

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            ("release-recovery.md", "not when you push a tag"),
            ("release-recovery.zh-CN.md", "单推 tag 不会触发它"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_recovery_page_says_the_tests_workflow_ignores_a_tag_push(
        self, doc: str, said: str
    ) -> None:
        assert said in _read(DOCS / doc)

    @pytest.mark.parametrize(
        "doc",
        ["release-recovery.md", "release-recovery.zh-CN.md", "troubleshooting.md"],
    )
    def test_the_manual_open_vsx_commands_use_the_variable_that_ci_uses(
        self, doc: str
    ) -> None:
        workflow = _read(WORKFLOWS / "release.yml")
        assert "OVSX_TOKEN: ${{ secrets.OPEN_VSX_TOKEN }}" in workflow
        text = _read(DOCS / doc)
        assert '-p "$OVSX_TOKEN"' in text
        assert "OPENVSX_TOKEN" not in text


class TestTheTaskEventsOnTheWire:
    def test_the_docs_name_the_progress_lines_that_the_server_sends(self) -> None:
        source = _read(
            REPO_ROOT / "src" / "ai_intervention_agent" / "server_feedback.py"
        )
        events = ("task.created", "task.notified", "task.completed", "task.failed")
        for event in events:
            assert f'"{event}"' in source, f"the server no longer logs {event!r}"
        for doc in ("mcp_tools.md", "mcp_tools.zh-CN.md"):
            text = _read(DOCS / doc)
            for event in events:
                assert f"`{event}`" in text, f"{doc} does not name the event {event!r}"
            for line in (
                "Created interactive feedback task",
                "Waiting for human feedback on task",
                "Received human feedback for task",
            ):
                assert line in text, f"{doc} no longer names the progress line {line!r}"
                assert line in source, f"the server no longer sends {line!r}"


def _after(text: str, start: str) -> str:
    """The text that follows the first line that starts with ``start``."""
    parts = re.split(rf"^{re.escape(start)}", text, maxsplit=1, flags=re.M)
    assert len(parts) == 2, f"no line starts with {start!r}"
    return parts[1]


class TestTheImageType:
    """``mimeType`` of a returned image is the type of the upload, not always ``image/png``."""

    JPEG_HEAD = base64.b64encode(b"\xff\xd8\xff\xe0" + b"0" * 32).decode()

    @pytest.mark.parametrize(
        ("sent", "expected"),
        [
            ("image/webp", "image/webp"),
            ("IMAGE/JPG; charset=x", "image/jpeg"),
            ("image/png", "image/png"),
            (None, "image/jpeg"),
        ],
    )
    def test_the_type_comes_from_the_upload(
        self, sent: str | None, expected: str
    ) -> None:
        from ai_intervention_agent import server_config

        image = {"data": self.JPEG_HEAD}
        if sent is not None:
            image["content_type"] = sent
        content, _ = server_config._process_image(image, 0)
        assert content is not None
        assert content.mime_type == expected

    @pytest.mark.parametrize(
        ("doc", "start", "end", "said"),
        [
            (
                "mcp_tools.md",
                "#### Returns",
                "#### Runtime behavior",
                "`mimeType` is the type of the upload",
            ),
            (
                "mcp_tools.zh-CN.md",
                "#### 返回值",
                "#### 运行时行为",
                "`mimeType` 是上传图本身的类型",
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_docs_say_so(self, doc: str, start: str, end: str, said: str) -> None:
        section = _section(_read(DOCS / doc), start, end)
        assert said in section
        assert "`image/jpeg`" in section


class TestWhenAFailedCallGivesUp:
    def test_the_third_failure_in_a_row_is_the_first_that_gives_up(self) -> None:
        from ai_intervention_agent import server_feedback

        assert server_feedback._FAILURE_STREAK_LIMIT == 3

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            ("mcp_tools.md", "From the third failure in a row"),
            ("mcp_tools.zh-CN.md", "连续第三次失败起"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_docs_say_so_and_name_the_follow_up_sentences(
        self, doc: str, said: str
    ) -> None:
        line = next(
            row
            for row in _read(DOCS / doc).splitlines()
            if "feedback.resubmit_prompt" in row and "resubmit_followups" in row
        )
        assert said in line

    def test_the_follow_up_sentences_are_a_real_setting(self) -> None:
        assert "resubmit_followups" in _read(REPO_ROOT / "config.toml.default")

    def test_the_first_two_failed_calls_get_the_call_again_prompt(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        from ai_intervention_agent import server_config, server_feedback

        monkeypatch.setattr(
            server_config, "get_feedback_prompts", lambda: ("CALL AGAIN", "")
        )
        server_feedback._FAILURE_STREAK.clear()
        try:
            texts = [
                server_feedback._failed_call_response("the port is taken")[0].text
                for _ in range(3)
            ]
        finally:
            server_feedback._FAILURE_STREAK.clear()
        assert texts[:2] == ["CALL AGAIN", "CALL AGAIN"]
        assert "CALL AGAIN" not in texts[2]
        assert "the port is taken" in texts[2]

    @pytest.mark.parametrize(
        ("doc", "pieces"),
        [
            (
                "troubleshooting.md",
                [
                    "The first two failures in a row tell the AI to call again.",
                    "From the third failure in a row, the agent reports the failure",
                ],
            ),
            (
                "troubleshooting.zh-CN.md",
                [
                    "连续失败的前两次，AI 会收到「请再调用一次」的提示",
                    "从连续第三次失败起，agent 说明失败并停止空转",
                ],
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_troubleshooting_page_says_which_failures_get_which_answer(
        self, doc: str, pieces: list[str]
    ) -> None:
        text = " ".join(_read(DOCS / doc).split())
        for piece in pieces:
            assert piece in text, piece


class TestTheCiGateFlags:
    def test_the_script_has_both_flags(self) -> None:
        source = _read(REPO_ROOT / "scripts" / "ci_gate.py")
        assert '"--ci"' in source
        assert '"--with-coverage"' in source

    def test_the_tests_workflow_measures_coverage_on_one_python_version(self) -> None:
        workflow = _read(WORKFLOWS / "test.yml")
        steps = re.findall(
            r"- name: [^\n]*\n\s+if: ([^\n]+)\n\s+run: [^\n]*ci_gate\.py --ci --with-coverage",
            workflow,
        )
        assert steps == ["matrix.python-version == '3.11'"]

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            (
                "workflow.md",
                "`uv run python scripts/ci_gate.py --ci` (add `--with-coverage` to measure coverage",
            ),
            (
                "workflow.zh-CN.md",
                "`uv run python scripts/ci_gate.py --ci`（要统计覆盖率就加 `--with-coverage`",
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_docs_show_the_ci_mode_without_coverage(
        self, doc: str, said: str
    ) -> None:
        assert said in _read(DOCS / doc)


class TestTheRoutesThatTakeTheApiToken:
    SYSTEM = SRC / "web_ui_routes" / "system.py"
    GUARDS = {
        '"/api/system/rotate-api-token", methods=["POST"]': "_is_loopback_request",
        '"/api/system/api-token-info", methods=["GET"]': "_is_loopback_request",
        '"/api/system/log-level", methods=["POST"]': "_is_authorized",
        '"/api/system/open-config-file", methods=["POST"]': "_is_authorized",
        '"/api/system/open-config-file/info", methods=["GET"]': "_is_authorized",
    }

    @pytest.mark.parametrize(("route", "guard"), list(GUARDS.items()))
    def test_each_route_uses_the_guard_that_the_docs_imply(
        self, route: str, guard: str
    ) -> None:
        source = _read(self.SYSTEM)
        tail = source.split(f"@self.app.route({route})", 1)[1]
        first = re.search(r"if not (_is_\w+)\(\):", tail)
        assert first is not None
        assert first.group(1) == guard

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            ("deployment.md", "The last three routes also\naccept the API token."),
            ("deployment.zh-CN.md", "后三个路由也接受 API token。"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_deployment_page_lists_the_two_local_routes_first(
        self, doc: str, said: str
    ) -> None:
        text = _read(DOCS / doc)
        assert said in text
        routes = [
            "rotate-api-token",
            "api-token-info",
            "log-level",
            "open-config-file`",
            "open-config-file/info",
        ]
        start = text.index("`POST /api/system/rotate-api-token`")
        positions = [text.index(route, start) for route in routes]
        assert positions == sorted(positions)


class TestTheReleaseBuildJob:
    COMMANDS = [
        "scripts/bump_version.py --check",
        "scripts/ci_gate.py --ci --skip-version-check",
        "uv build",
        "twine check",
        "npm ci",
        "scripts/dependency_audit.py --gate release",
        "npm run vscode:check",
    ]

    def test_the_workflow_runs_them_in_this_order(self) -> None:
        text = _read(WORKFLOWS / "release.yml")
        build = text.split("\n  build:\n", 1)[1].split("\n  publish:\n", 1)[0]
        positions = [build.index(command) for command in self.COMMANDS]
        assert positions == sorted(positions)

    @pytest.mark.parametrize(
        "doc", ["release-recovery.md", "release-recovery.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_recovery_page_names_them_in_the_same_order(self, doc: str) -> None:
        line = next(
            row
            for row in _read(DOCS / doc).splitlines()
            if row.startswith("1. **Build (sdist + wheel)**")
        )
        positions = [line.index(command) for command in self.COMMANDS]
        assert positions == sorted(positions)

    def test_open_vsx_publishes_only_with_a_token(self) -> None:
        workflow = _read(WORKFLOWS / "release.yml")
        assert "if: env.OVSX_TOKEN != ''" in workflow
        assert "OPEN_VSX_TOKEN secret not configured, skipping" in workflow
        assert "`OPEN_VSX_TOKEN` secret" in _read(DOCS / "release-checklist.md")

    def test_the_freshness_check_looks_at_the_commits_after_the_latest_tag(
        self,
    ) -> None:
        script = _read(REPO_ROOT / "scripts" / "check_changelog_freshness.py")
        assert "if new_commits > 0:" in script
        assert "while commits exist after the latest tag" in _read(
            DOCS / "release-checklist.md"
        )


class TestTheLogLineOfAFailedNotification:
    def test_the_worker_logs_it_at_error_level(self) -> None:
        source = _read(SRC / "notification_manager.py")
        assert 'logger.error(f"处理通知事件失败' in source

    @pytest.mark.parametrize(
        ("doc", "said", "stale"),
        [
            ("troubleshooting.md", "(an `ERROR` line)", "DEBUG MCP log"),
            ("troubleshooting.zh-CN.md", "（`ERROR` 行）", "DEBUG MCP 日志"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_troubleshooting_page_names_the_level(
        self, doc: str, said: str, stale: str
    ) -> None:
        text = _read(DOCS / doc)
        assert said in text
        assert stale not in text


class TestTheTaskSnapshotPath:
    def test_the_snapshot_sits_in_the_data_folder_of_the_package(self) -> None:
        """The test run moves the snapshot to a temp folder, so read the real rule from the source."""
        source = _read(SRC / "task_queue_singleton.py")
        assert 'Path(__file__).resolve().parent / "data" / "tasks.json"' in source
        assert 'f"{base.stem}-{_bound_port}{base.suffix}"' in source

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            ("troubleshooting.md", "`data/tasks-<port>.json` in the package directory"),
            ("troubleshooting.zh-CN.md", "包目录下的 `data/tasks-<端口>.json`"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_troubleshooting_page_says_where(self, doc: str, said: str) -> None:
        assert said in _read(DOCS / doc)

    @pytest.mark.parametrize(
        "doc", ["architecture.md", "architecture.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_overview_diagram_puts_the_snapshot_in_the_data_folder(
        self, doc: str
    ) -> None:
        node = re.search(r"E1\[([^\]]*)\]", _read(DOCS / doc))
        assert node, "the overview diagram has no E1 node"
        assert "data/tasks-PORT.json" in node.group(1)


class TestTheToastConstants:
    PANEL = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
    WEB_UI_JS = SRC / "static" / "js"

    def test_the_two_caps_exist_in_the_vscode_panel_only(self) -> None:
        panel = _read(self.PANEL)
        for name in ("TOAST_DEDUPE_WINDOW_MS", "TOAST_MAX_VISIBLE"):
            assert re.search(rf"var\s+{name}\s*=\s*\d+", panel)
            for script in self.WEB_UI_JS.glob("*.js"):
                assert name not in _read(script), f"{script.name} declares {name}"

    def test_the_toast_times_match_the_status_note(self) -> None:
        panel = _read(self.PANEL)
        assert "timeoutMs: 2600" in panel
        assert "1800" in panel
        assert "const _ERROR_TOAST_MS = 6000;" in _read(self.WEB_UI_JS / "app.js")

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            ("noise-levels.md", "toast code: 1.8 s by default, 6 s for an error"),
            ("noise-levels.zh-CN.md", "默认 1.8 秒，错误 6 秒"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_note_scopes_its_numbers_and_invents_no_key(
        self, doc: str, said: str
    ) -> None:
        text = _read(DOCS / doc)
        assert said in text
        assert "VS Code" in text.split("## ", 1)[0]
        assert "aiia.toast." not in text


class TestTheDevelopFromSourceSteps:
    PACKAGE = REPO_ROOT / "packages" / "vscode"

    def test_the_compile_command_in_the_readme_is_a_real_script(self) -> None:
        import json

        root = json.loads(_read(REPO_ROOT / "package.json"))
        package = json.loads(_read(self.PACKAGE / "package.json"))
        assert "packages/vscode" in root["workspaces"]
        assert package["name"] == "ai-intervention-agent"
        assert "compile" in package["scripts"]
        assert package["main"].startswith("./dist/")

    @pytest.mark.parametrize("readme", ["README.md", "README.zh-CN.md"])
    def test_the_readme_compiles_first_and_opens_the_extension_folder(
        self, readme: str
    ) -> None:
        text = _read(self.PACKAGE / readme)
        assert "npm -w ai-intervention-agent run compile" in text
        assert "`packages/vscode`" in text
        assert "VS Code Extension Development" in text

    def test_the_repository_ships_no_launch_configuration(self) -> None:
        try:
            done = subprocess.run(
                ["git", "ls-files", "*launch.json"],
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
                timeout=60,
                check=True,
            )
        except (OSError, subprocess.CalledProcessError):
            pytest.skip("not a git checkout")
        assert done.stdout.strip() == ""


class TestTheMakefileEquivalents:
    ROWS = {
        "docs": [
            "uv run --frozen python scripts/generate_docs.py --lang en",
            "uv run --frozen python scripts/generate_docs.py --lang zh-CN",
        ],
        "docs-check": [
            "uv run --frozen python scripts/generate_docs.py --lang en --check",
            "uv run --frozen python scripts/generate_docs.py --lang zh-CN --check",
        ],
        "lint": [
            "uv run --frozen ruff format .",
            "uv run --frozen ruff check .",
            "uv run --frozen ty check .",
        ],
        "test": ["uv run --frozen pytest -q"],
        "dependency-audit": [
            "uv run --frozen python scripts/dependency_audit.py --gate local"
        ],
        "pre-commit": ["uv run --frozen pre-commit run --all-files"],
    }

    @staticmethod
    def _recipe(target: str) -> list[str]:
        text = _read(REPO_ROOT / "Makefile")
        block = re.search(rf"^{re.escape(target)}:\n((?:\t.*\n)+)", text, re.M)
        assert block, f"the Makefile has no target {target!r}"
        return [line.strip() for line in block.group(1).splitlines()]

    @pytest.mark.parametrize("target", list(ROWS))
    def test_the_recipe_is_what_the_table_lists(self, target: str) -> None:
        assert self._recipe(target) == self.ROWS[target]

    def test_the_scripts_readme_shows_each_command_in_full(self) -> None:
        readme = _read(REPO_ROOT / "scripts" / "README.md")
        for target, commands in self.ROWS.items():
            row = next(
                line
                for line in readme.splitlines()
                if line.startswith(f"| `make {target}` |")
            )
            assert f"`{commands[0]}`" in row, row
            for command in commands[1:]:
                assert (
                    command.removeprefix(
                        "uv run --frozen python scripts/generate_docs.py "
                    )
                    in row
                )


class TestWhatTheBenchmarkScriptMeasures:
    SCRIPT = REPO_ROOT / "scripts" / "perf_e2e_bench.py"

    def test_it_times_the_web_ui_and_never_calls_the_tool(self) -> None:
        source = _read(self.SCRIPT)
        for name in (
            "bench_import_web_ui",
            "bench_spawn_to_listen",
            "bench_html_render",
            "bench_api_round_trip",
        ):
            assert f"def {name}(" in source
        assert "interactive_feedback" not in source

    def test_the_scripts_readme_says_so(self) -> None:
        readme = _read(REPO_ROOT / "scripts" / "README.md")
        entry = _after(readme, "- [`perf_e2e_bench.py`](perf_e2e_bench.py):").split(
            "- [`perf_gate.py`]", 1
        )[0]
        assert "Web UI latency benchmark" in entry
        assert "interactive_feedback" not in entry


class TestWhenTheChangelogFreshnessCheckFails:
    @staticmethod
    def _empty(body: str) -> bool:
        path = REPO_ROOT / "scripts" / "check_changelog_freshness.py"
        spec = importlib.util.spec_from_file_location("freshness_probe", path)
        assert spec is not None and spec.loader is not None
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module.unreleased_is_empty(body)

    @pytest.mark.parametrize(
        ("body", "empty"),
        [
            ("", True),
            ("### Added\n\n### Changed\n\n", True),
            ("### Fixed\n- one thing\n", False),
            ("### Security\n- one thing\n", False),
        ],
    )
    def test_any_heading_with_text_makes_the_section_non_empty(
        self, body: str, empty: bool
    ) -> None:
        assert self._empty(body) is empty

    def test_the_scripts_readme_says_any_heading(self) -> None:
        readme = _read(REPO_ROOT / "scripts" / "README.md")
        assert "has text under at\n  least one `###` heading" in readme


class TestWhatTheDependabotGroupsHold:
    def test_neither_npm_manifest_has_a_runtime_dependency(self) -> None:
        for manifest in ("package.json", "packages/vscode/package.json"):
            data = json.loads(_read(REPO_ROOT / manifest))
            assert not data.get("dependencies"), (
                f"{manifest} has runtime dependencies: update the comment of the "
                "npm-prod group in .github/dependabot.yml"
            )

    def test_the_comment_names_no_python_package(self) -> None:
        text = _read(REPO_ROOT / ".github" / "dependabot.yml")
        assert "flask/werkzeug/pillow" not in text
        assert "目前两个 package.json" in text


class TestWhenTheNotificationDebugKeyApplies:
    def test_the_logger_level_is_set_once_when_the_manager_starts(self) -> None:
        source = _read(SRC / "notification_manager.py")
        assert source.count("logger.setLevel(") == 1
        assert re.search(
            r"if self\.config\.debug:\n\s+logger\.setLevel\(logging\.DEBUG\)", source
        )
        assert source.count("self.config.debug") == 3  # test, refresh, stats

    @pytest.mark.parametrize(
        ("doc", "phrases"),
        [
            (
                "configuration.md",
                [
                    "(except `notification.debug`)",
                    "`web_ui.log_level`, `notification.debug`",
                    "Read once when the notification manager starts",
                ],
            ),
            (
                "configuration.zh-CN.md",
                [
                    "（`notification.debug` 除外）",
                    "`web_ui.log_level`、`notification.debug`",
                    "通知管理器启动时读取一次",
                ],
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_configuration_guide_says_so(
        self, doc: str, phrases: list[str]
    ) -> None:
        text = _read(DOCS / doc)
        for phrase in phrases:
            assert phrase in text, phrase

    def test_the_template_says_so(self) -> None:
        template = _read(REPO_ROOT / "config.toml.default")
        assert "read once at start, restart to apply" in template


class TestTheContributorGuideNamesWhatTheTestsCheck:
    GUIDES = (
        DOCS / "contributor-guide-invariant-tests.md",
        DOCS / "contributor-guide-invariant-tests.zh-CN.md",
    )

    def test_every_constant_a_guide_names_exists_in_the_code(self) -> None:
        # This file names the wrong constant on purpose (in a test below), so it is not read.
        corpus = "\n".join(
            _read(path)
            for folder in (SRC, REPO_ROOT / "tests", REPO_ROOT / "scripts")
            for path in folder.rglob("*.py")
            if path.resolve() != Path(__file__).resolve()
        )
        missing: list[str] = []
        for guide in self.GUIDES:
            for name in sorted(
                set(re.findall(r"`([A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+)`", _read(guide)))
            ):
                if name not in corpus:
                    missing.append(f"{guide.name}: {name}")
        assert missing == []

    def test_the_event_registry_is_event_schemas(self) -> None:
        source = _read(SRC / "sse_event_schemas.py")
        assert re.search(r"^EVENT_SCHEMAS\b", source, re.M)
        for guide in self.GUIDES:
            assert "KNOWN_SSE_EVENTS" not in _read(guide)

    def test_the_documented_commands_test_checks_names_and_does_not_run_them(
        self,
    ) -> None:
        source = _read(
            REPO_ROOT / "tests" / "test_documented_commands_and_endpoints_exist_r872.py"
        )
        assert "subprocess" not in source
        english = _read(self.GUIDES[0])
        assert "exist and run" not in english

    def test_the_link_test_checks_absolute_links(self) -> None:
        source = _read(
            REPO_ROOT / "tests" / "test_links_into_the_repo_resolve_r1091.py"
        )
        assert "github.com" in source and "blob/main" in source
        english = _read(self.GUIDES[0])
        assert "Relative links from docs to repo paths resolve" not in english

    def test_the_contrast_test_covers_every_opaque_background(self) -> None:
        source = _read(
            REPO_ROOT / "tests" / "test_white_text_contrast_everywhere_r983.py"
        )
        assert "White text on opaque backgrounds" in source
        assert "White text on any opaque background" in _read(self.GUIDES[0])

    def test_the_vocabulary_row_names_both_product_pages(self) -> None:
        source = _read(REPO_ROOT / "tests" / "test_the_screens_use_one_vocabulary.py")
        assert '"docs" / "product.md"' in source
        assert '"docs" / "product.zh-CN.md"' in source
        for guide in self.GUIDES:
            row = next(
                line
                for line in _read(guide).splitlines()
                if "test_the_screens_use_one_vocabulary.py" in line
            )
            assert "`docs/product.md`" in row
            assert "`docs/product.zh-CN.md`" in row


class TestThePseudoLocaleSetting:
    MANIFEST = REPO_ROOT / "packages" / "vscode" / "package.json"

    def test_the_manifest_marks_it_experimental_and_off(self) -> None:
        setting = json.loads(_read(self.MANIFEST))["contributes"]["configuration"][
            "properties"
        ]["ai-intervention-agent.i18n.pseudoLocale"]
        assert setting["default"] is False
        assert "experimental" in setting["tags"]

    def test_the_readmes_say_what_the_settings_page_says(self) -> None:
        english = _read(REPO_ROOT / "packages" / "vscode" / "README.md")
        chinese = _read(REPO_ROOT / "packages" / "vscode" / "README.zh-CN.md")
        assert "without leaving English" not in english
        assert "Developer-only: leave it off for daily use" in english
        assert "仅限开发者，日常使用请保持关闭" in chinese


class TestTheColdStartBudgets:
    TEST = REPO_ROOT / "tests" / "test_feat_cold_start_perf_baseline_r344.py"
    ROWS = {
        "performance.md": (
            "### Cold-start test budgets",
            {
                "First read of the configuration": "config_manager_get",
                "Create `NotificationManager`": "notification_manager_init",
                "Create `TaskQueue`": "task_queue_init",
                "Full sequence in a new process": "total_cold_start",
            },
        ),
        "performance.zh-CN.md": (
            "### 冷启动测试预算",
            {
                "首次读取配置": "config_manager_get",
                "创建 `NotificationManager`": "notification_manager_init",
                "创建 `TaskQueue`": "task_queue_init",
                "在新进程里跑完整序列": "total_cold_start",
            },
        ),
    }

    @classmethod
    def _literal(cls, name: str) -> dict[str, int]:
        for node in ast.parse(_read(cls.TEST)).body:
            if not isinstance(node, ast.Assign):
                continue
            target = node.targets[0]
            if isinstance(target, ast.Name) and target.id == name:
                return ast.literal_eval(node.value)
        raise AssertionError(name)

    def test_every_budget_in_the_test_is_asserted(self) -> None:
        source = _read(self.TEST)
        for key in self._literal("PERF_BUDGETS"):
            used = source.count(f'PERF_BUDGETS["{key}"]') + source.count(
                f'_perf_budget_ms("{key}")'
            )
            assert used >= 1, f"{key} is never asserted"

    @pytest.mark.parametrize("doc", sorted(ROWS), ids=["en", "zh-CN"])
    def test_the_table_lists_the_budgets_the_test_asserts(self, doc: str) -> None:
        heading, rows = self.ROWS[doc]
        budgets = self._literal("PERF_BUDGETS")
        github = self._literal("GITHUB_COVERAGE_PERF_BUDGETS")
        assert sorted(rows.values()) == sorted(budgets)
        table = _section(_read(DOCS / doc), heading, "## ")
        cells = re.findall(r"^\| ([^|]+?) \| (\d+)([^|]*) \|$", table, re.M)
        assert len(cells) == len(rows), cells
        for label, key in rows.items():
            (row,) = [cell for cell in cells if cell[0].startswith(label)]
            assert int(row[1]) == budgets[key], (label, row)
            if key in github:
                assert str(github[key]) in row[2], (label, row)
        assert not [cell for cell in cells if cell[0].startswith(("Import", "导入"))]


class TestTheDependencyAuditPage:
    SCRIPT = REPO_ROOT / "scripts" / "dependency_audit.py"
    PAGE = DOCS / "security" / "dependency-audit.md"

    @classmethod
    def _module(cls):
        spec = importlib.util.spec_from_file_location(
            "dependency_audit_probe", cls.SCRIPT
        )
        assert spec is not None and spec.loader is not None
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module

    def test_the_gate_value_only_labels_the_output(self) -> None:
        source = _read(self.SCRIPT)
        assert source.count("args.gate") == 1
        assert 'print(f"[dependency-audit] gate={args.gate}")' in source
        assert 'choices=("local", "pr", "release")' in source

    def test_an_accepted_finding_makes_every_level_check_the_package(self) -> None:
        source = _read(self.SCRIPT)
        assert re.search(
            r"if accepted:\n\s+_assert_accepted_npm_not_packaged\(\)", source
        )

    def test_mocha_keeps_only_the_brace_expansion_chain_exception(self) -> None:
        accepted = self._module()._is_accepted_npm_finding
        assert accepted("mocha", {"via": ["brace-expansion"]})
        assert not accepted("mocha", {"via": ["diff", "serialize-javascript"]})
        for name in ("@vscode/test-cli", "diff", "serialize-javascript"):
            assert not accepted(name, {"via": ["brace-expansion"]})

    def test_the_page_says_so(self) -> None:
        page = " ".join(_read(self.PAGE).split())
        for phrase in (
            "The three levels run the same checks. The `--gate` value only labels the output.",
            "every level prints a warning and checks the package dry-run",
            "`mocha` keeps only the exception for the `brace-expansion` chain",
            "A `mocha` finding that comes through `diff` or `serialize-javascript` fails the gate.",
        ):
            assert phrase in page, phrase


class TestTheProductPages:
    PAGES = {"en": DOCS / "product.md", "zh-CN": DOCS / "product.zh-CN.md"}
    WEB_LOCALES = SRC / "static" / "locales"
    PANEL = REPO_ROOT / "packages" / "vscode"

    def test_no_screen_can_add_time_by_hand(self) -> None:
        for script in (
            SRC / "static" / "js" / "multi_task.js",
            self.PANEL / "webview-ui.js",
        ):
            source = _read(script)
            assert re.search(r"""reason:\s*['"]typing['"]""", source), script.name
            assert not re.search(r"""reason:\s*['"]manual['"]""", source), script.name

    @pytest.mark.parametrize(
        ("language", "pieces"),
        [
            (
                "en",
                [
                    "up to {typing} times for each question",
                    "A script can also add time with `POST /api/tasks/{{id}}/extend`, "
                    "{manual} times for each question.",
                ],
            ),
            (
                "zh-CN",
                [
                    "每条提问最多 {typing} 次",
                    "脚本也可以调用 `POST /api/tasks/{{id}}/extend` 手动加时，"
                    "每条提问最多 {manual} 次",
                ],
            ),
        ],
    )
    def test_the_extra_time_row_names_the_route_and_both_limits(
        self, language: str, pieces: list[str]
    ) -> None:
        from ai_intervention_agent.web_ui_routes.task import (
            COUNTDOWN_EXTENDS_MAX,
            COUNTDOWN_TYPING_EXTENDS_MAX,
        )

        page = _read(self.PAGES[language])
        for piece in pieces:
            said = piece.format(
                typing=COUNTDOWN_TYPING_EXTENDS_MAX, manual=COUNTDOWN_EXTENDS_MAX
            )
            assert said in page, said
        assert "by hand, 3 times" not in page
        assert "你也可以手动加时" not in page

    def test_only_the_web_page_has_the_status_and_shortcut_sections(self) -> None:
        panel_code = _read(self.PANEL / "webview.ts")
        for key in ("statusSection", "shortcutsSection"):
            assert f"settings.{key}" not in panel_code
        assert 'data-i18n="settings.config.title"' in panel_code

    @pytest.mark.parametrize("language", ["en", "zh-CN"])
    def test_the_settings_sentence_says_what_each_screen_has(
        self, language: str
    ) -> None:
        web = json.loads(_read(self.WEB_LOCALES / f"{language}.json"))["settings"]
        panel = json.loads(_read(self.PANEL / "locales" / f"{language}.json"))[
            "settings"
        ]["config"]["title"]
        page = _read(self.PAGES[language])
        for label in (web["configSection"], panel, web["statusSection"]):
            assert f"**{label}**" in page, label
        if language == "en":
            assert f"the VS Code panel adds **{panel}**" in page
            assert (
                f"Only the web page has **{web['statusSection']}** and "
                f"**{web['shortcutsSection']}**"
            ) in page
        else:
            assert f"VS Code 面板多一个 **{panel}**" in page
            assert (
                f"**{web['statusSection']}**和 **{web['shortcutsSection']}**只有网页有"
            ) in page

    @pytest.mark.parametrize(
        ("readme", "language", "said"),
        [
            ("README.md", "en", "and added text)"),
            ("README.zh-CN.md", "zh-CN", "和附加语）"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_panel_readme_names_the_rule_field_as_the_panel_does(
        self, readme: str, language: str, said: str
    ) -> None:
        label = json.loads(_read(self.PANEL / "locales" / f"{language}.json"))[
            "settings"
        ]["feedback"]["presetSuffix"]
        assert label.lower() in said.lower()
        assert said in _read(self.PANEL / readme)


class TestOneNameForTheReplyBox:
    """The text area is the reply box on every page the user reads."""

    def test_no_text_calls_it_the_feedback_box(self) -> None:
        files = [
            *DOCS.rglob("*.md"),
            REPO_ROOT / "README.md",
            REPO_ROOT / "README.zh-CN.md",
            REPO_ROOT / "config.toml.default",
            REPO_ROOT / "packages" / "vscode" / "README.md",
            REPO_ROOT / "packages" / "vscode" / "README.zh-CN.md",
            SRC / "skill_catalog.py",
            SRC / "web_ui_routes" / "skills.py",
            REPO_ROOT / "scripts" / "generate_docs.py",
            *(SRC / "static" / "locales").glob("*.json"),
        ]
        found = [
            path.relative_to(REPO_ROOT).as_posix()
            for path in files
            if re.search(r"feedback box|反馈输入框", _read(path), re.I)
        ]
        assert not found, found


class TestTheConfigTemplateComments:
    TEMPLATE = REPO_ROOT / "config.toml.default"

    def _comment_above(self, key: str) -> str:
        lines = _read(self.TEMPLATE).splitlines()
        index = next(i for i, line in enumerate(lines) if line.startswith(f"{key} ="))
        return lines[index - 1]

    def test_each_mobile_key_has_its_own_comment(self) -> None:
        assert "no effect" in self._comment_above("mobile_optimized")
        vibrate = self._comment_above("mobile_vibrate")
        assert vibrate.startswith("# ")
        assert "no effect" not in vibrate

    def test_the_page_vibrates_when_the_vibration_key_is_on(self) -> None:
        page = _read(SRC / "static" / "js" / "notification-manager.js")
        assert page.count("this.config.mobileVibrate && 'vibrate' in navigator") == 2

    def _comment_block_above(self, key: str) -> str:
        lines = _read(self.TEMPLATE).splitlines()
        index = next(i for i, line in enumerate(lines) if line.startswith(f"{key} ="))
        block: list[str] = []
        while index > 0 and lines[index - 1].startswith("#"):
            index -= 1
            block.insert(0, lines[index])
        return "\n".join(block)

    def test_the_ttl_comment_says_what_zero_does(self) -> None:
        from types import SimpleNamespace

        from ai_intervention_agent.bark_options import payload_options

        assert payload_options(SimpleNamespace(bark_ttl=0)) == {}
        assert payload_options(SimpleNamespace(bark_ttl=3600)) == {"ttl": 3600}
        block = self._comment_block_above("bark_ttl")
        assert "0 = the Bark app decides" in block
        assert "sends no ttl" in block
        assert "no expiry" not in block


class TestTheOfflineCacheName:
    @pytest.mark.parametrize(
        "doc", ["performance.md", "performance.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_performance_guide_names_the_cache_of_the_service_worker(
        self, doc: str
    ) -> None:
        worker = _read(SRC / "static" / "js" / "notification-service-worker.js")
        match = re.search(r"const OFFLINE_CACHE_NAME = '([^']+)'", worker)
        assert match, "the service worker does not name its offline cache"
        assert f"| `OFFLINE_CACHE_NAME` | `{match.group(1)}` |" in _read(DOCS / doc)


class TestTheFilesTheObservabilityPageNames:
    @pytest.mark.parametrize(
        "doc", ["README.md", "README.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_every_python_file_it_names_exists(self, doc: str) -> None:
        page = _read(DOCS / "observability" / doc)
        names = set(re.findall(r"\b([A-Za-z0-9_]+\.py)\b", page))
        assert names, "the page names no Python file"
        existing = {
            path.name
            for root in (SRC, REPO_ROOT / "scripts", REPO_ROOT / "tests")
            for path in root.rglob("*.py")
        }
        assert sorted(names - existing) == []


class TestTheDocsIndexAndTheContributingGuide:
    @pytest.mark.parametrize(
        ("index", "workflow", "in_blurb", "in_page"),
        [
            ("README.md", "workflow.md", "branches", "branch"),
            ("README.zh-CN.md", "workflow.zh-CN.md", "分支", "分支"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_index_names_only_what_the_workflow_page_covers(
        self, index: str, workflow: str, in_blurb: str, in_page: str
    ) -> None:
        blurb = next(
            line
            for line in _read(DOCS / index).splitlines()
            if f"]({workflow})" in line
        )
        if in_blurb in blurb:
            assert in_page in _read(DOCS / workflow).lower()

    @pytest.mark.parametrize(
        ("index", "api_page"),
        [("README.md", "api/index.md"), ("README.zh-CN.md", "api.zh-CN/index.md")],
        ids=["en", "zh-CN"],
    )
    def test_the_index_names_the_command_that_writes_both_api_trees(
        self, index: str, api_page: str
    ) -> None:
        recipe = re.search(
            r"^docs:\n((?:\t.*\n)+)", _read(REPO_ROOT / "Makefile"), re.M
        )
        assert recipe, "the Makefile has no docs target"
        assert "--lang en" in recipe.group(1)
        assert "--lang zh-CN" in recipe.group(1)
        line = next(
            row for row in _read(DOCS / index).splitlines() if f"]({api_page})" in row
        )
        assert "`make docs`" in line
        assert "scripts/generate_docs.py" not in line

    @pytest.mark.parametrize(
        ("guide", "said"),
        [
            (
                "CONTRIBUTING.md",
                "A path that starts with\n`static/` is under `src/ai_intervention_agent/`.",
            ),
            (
                "CONTRIBUTING.zh-CN.md",
                "以 `static/` 开头的路径在 `src/ai_intervention_agent/` 下。",
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_wrapper_table_says_where_static_is(
        self, guide: str, said: str
    ) -> None:
        assert not (REPO_ROOT / "static").exists()
        assert (SRC / "static" / "js" / "app.js").is_file()
        assert said in _read(REPO_ROOT / ".github" / guide)
