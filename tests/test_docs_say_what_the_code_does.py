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
send a notification, the cold-start budgets, what the dependency audit gate does, how an item of
``predefined_options`` is read, when the Web UI starts, which log level the local image lines
use, which edit of ``external_base_url`` needs a restart, what the default gate does to the
lock file, what the extension does with the server address, when a page that is already
open uses new notification values, which service names mDNS accepts, and what a countdown
below 10 becomes.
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


def _logger_texts(path: Path, level: str) -> list[str]:
    """The fixed text of every ``logger.<level>(...)`` call in the file (the f-string parts)."""
    texts: list[str] = []
    for node in ast.walk(ast.parse(_read(path))):
        if not (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Attribute)
            and node.func.attr == level
            and isinstance(node.func.value, ast.Name)
            and node.func.value.id == "logger"
            and node.args
        ):
            continue
        first = node.args[0]
        parts = first.values if isinstance(first, ast.JoinedStr) else [first]
        texts.append(
            "".join(
                part.value
                for part in parts
                if isinstance(part, ast.Constant) and isinstance(part.value, str)
            )
        )
    return texts


def _calls_named(tree: ast.AST, name: str) -> int:
    """How many calls to a function or method called ``name`` the tree holds."""
    return sum(
        1
        for node in ast.walk(tree)
        if isinstance(node, ast.Call)
        and name in (getattr(node.func, "id", None), getattr(node.func, "attr", None))
    )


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
                    "连续失败的前两次，AI 会收到重调提示，让它再调用一次",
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
        assert "OPEN_VSX_TOKEN 未配置，跳过 Open VSX 发布" in workflow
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
            ("troubleshooting.md", "an `ERROR` line", "DEBUG MCP log"),
            ("troubleshooting.zh-CN.md", "（一条 `ERROR` 日志）", "DEBUG MCP 日志"),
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

    def test_only_a_new_server_address_rebuilds_the_page(self) -> None:
        """The page's HTML reads the setting; no listener rebuilds that HTML when it changes."""
        for name in ("extension.ts", "webview.ts"):
            source = _read(REPO_ROOT / "packages" / "vscode" / name)
            keys = set(re.findall(r'affectsConfiguration\("([^"]+)"\)', source))
            assert keys <= {"ai-intervention-agent.serverUrl"}, (name, keys)

    @pytest.mark.parametrize(
        ("name", "said"),
        [
            ("package.nls.json", "reload the window after you change it"),
            ("package.nls.zh-cn.json", "重新加载窗口"),
            ("package.nls.zh-tw.json", "重新載入視窗"),
        ],
        ids=["en", "zh-CN", "zh-TW"],
    )
    def test_the_settings_page_says_to_reload_the_window(
        self, name: str, said: str
    ) -> None:
        texts = json.loads(_read(self.MANIFEST.parent / name))
        for key in (
            "config.i18nPseudoLocale.description",
            "config.i18nPseudoLocale.markdownDescription",
        ):
            assert said in texts[key].lower(), key

    @pytest.mark.parametrize(
        ("path", "marker", "said"),
        [
            (
                "packages/vscode/README.md",
                "`ai-intervention-agent.i18n.pseudoLocale`",
                "Reload the window after you change it",
            ),
            (
                "packages/vscode/README.zh-CN.md",
                "`ai-intervention-agent.i18n.pseudoLocale`",
                "改动后需重新加载窗口",
            ),
            (
                "docs/i18n.md",
                "**AI Intervention Agent › I18n: Pseudo Locale**",
                "reload the window after you change it",
            ),
        ],
        ids=["readme-en", "readme-zh-CN", "i18n-guide"],
    )
    def test_the_guides_say_to_reload_the_window(
        self, path: str, marker: str, said: str
    ) -> None:
        text = _read(REPO_ROOT / path)
        start = text.index(marker)
        assert said in " ".join(text[start : start + 700].split())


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
            "A floor that admits a release with a published advisory fails every gate level.",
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


class TestPredefinedOptionsAsRead:
    def test_an_option_over_the_limit_is_cut_not_dropped(self) -> None:
        from ai_intervention_agent import server_config

        limit = server_config.MAX_OPTION_LENGTH
        labels, defaults = server_config.clean_predefined_options(["x" * (limit + 1)])
        assert limit == 10_000
        assert server_config.OPTION_TRUNCATION_MARK == "..."
        assert labels == ["x" * limit + "..."]
        assert defaults == [False]

    def test_a_label_and_default_pair_is_an_item(self) -> None:
        from ai_intervention_agent import server_config

        labels, defaults = server_config.clean_predefined_options(
            [["Yes", True], ("No", False)]
        )
        assert labels == ["Yes", "No"]
        assert defaults == [True, False]

    def test_an_item_without_a_text_label_is_dropped(self) -> None:
        from ai_intervention_agent import server_config

        labels, defaults = server_config.clean_predefined_options(
            [7, {"label": 5}, "  ", {"label": ""}, "Keep"]
        )
        assert labels == ["Keep"]
        assert defaults == [False]

    @pytest.mark.parametrize(
        ("doc", "pieces"),
        [
            (
                "mcp_tools.md",
                [
                    "A `[label, default]` pair is accepted as an item too.",
                    "keeps its first 10000 characters and ends with `...`",
                    "An item without a text label (wrong type or empty) is dropped.",
                ],
            ),
            (
                "mcp_tools.zh-CN.md",
                [
                    "`[label, default]` 二元组也可以作为一项。",
                    "只保留前 10000 个字符，并以 `...` 结尾",
                    "没有文本 label 的元素（类型不对或为空）会被丢弃",
                ],
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_tools_guide_says_so(self, doc: str, pieces: list[str]) -> None:
        text = " ".join(_read(DOCS / doc).split())
        for piece in pieces:
            assert piece in text, piece


class TestWhenTheWebUiStarts:
    def test_the_feedback_call_starts_it_and_the_launch_does_not(self) -> None:
        feedback = ast.parse(_read(SRC / "server_feedback.py"))
        call = next(
            node
            for node in ast.walk(feedback)
            if isinstance(node, ast.AsyncFunctionDef)
            and node.name == "interactive_feedback"
        )
        assert _calls_named(call, "ensure_web_ui_running") >= 1
        assert (
            _calls_named(ast.parse(_read(SRC / "server.py")), "ensure_web_ui_running")
            == 0
        )

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            (
                "troubleshooting.md",
                "The MCP server starts the Web UI at the first `interactive_feedback` call",
            ),
            (
                "troubleshooting.zh-CN.md",
                "MCP 服务在第一次调用 `interactive_feedback` 时才启动 Web UI",
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_troubleshooting_page_says_so(self, doc: str, said: str) -> None:
        assert said in " ".join(_read(DOCS / doc).split())


class TestTheLocalImageLogLines:
    def test_the_count_is_info_and_each_skip_is_debug(self) -> None:
        path = SRC / "server_feedback.py"
        counts = [t for t in _logger_texts(path, "info") if "本地图片" in t]
        skips = [t for t in _logger_texts(path, "debug") if "本地图片被跳过" in t]
        assert len(counts) == 1
        assert "已附带" in counts[0]
        assert "跳过" in counts[0]
        assert len(skips) == 1
        for level in ("info", "warning", "error"):
            assert [
                t for t in _logger_texts(path, level) if "本地图片被跳过" in t
            ] == []

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            (
                "troubleshooting.md",
                "An `INFO` line counts the images sent and skipped. A `DEBUG` line for each skipped image gives the reason",
            ),
            (
                "troubleshooting.zh-CN.md",
                "一条 `INFO` 行统计已附带和跳过的张数，每张被跳过的图有一条 `DEBUG` 行写明原因",
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_troubleshooting_page_says_so(self, doc: str, said: str) -> None:
        assert said in " ".join(_read(DOCS / doc).split())


class TestTheRestartRowOfExternalBaseUrl:
    @pytest.mark.parametrize(
        ("doc", "start", "needles"),
        [
            (
                "configuration.md",
                "### When an edit takes effect",
                ("restart the MCP server", "reverse proxy"),
            ),
            (
                "configuration.zh-CN.md",
                "### 修改何时生效",
                ("重启 MCP 服务端", "反向代理"),
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_table_says_the_host_names_need_a_restart(
        self, doc: str, start: str, needles: tuple[str, str]
    ) -> None:
        section = _section(_read(DOCS / doc), start, "### ")
        (row,) = [
            line
            for line in section.splitlines()
            if line.startswith("| `web_ui.external_base_url`")
        ]
        for needle in needles:
            assert needle in row, needle


class TestTheContributorCommands:
    @pytest.mark.parametrize("guide", ["CONTRIBUTING.md", "CONTRIBUTING.zh-CN.md"])
    def test_every_pytest_command_runs_through_uv(self, guide: str) -> None:
        bare = [
            line
            for line in _read(REPO_ROOT / ".github" / guide).splitlines()
            if re.match(r"\s*(python -m )?pytest\b", line)
        ]
        assert bare == []


class TestTheDefaultGateAndTheLockFile:
    def test_only_the_check_mode_freezes_the_lock(self) -> None:
        tree = ast.parse(_read(REPO_ROOT / "scripts" / "ci_gate.py"))
        assert ast.unparse(tree).count("UV_FROZEN") == 1
        assert any(
            isinstance(node, ast.If)
            and ast.unparse(node.test) == "args.ci"
            and any("UV_FROZEN" in ast.unparse(stmt) for stmt in node.body)
            for node in ast.walk(tree)
        )

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            (
                "workflow.md",
                "(it may update `uv.lock`; the shortcuts below never do)",
            ),
            ("workflow.zh-CN.md", "（可能更新 `uv.lock`；下面的快捷命令不会）"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_workflow_guide_says_so(self, doc: str, said: str) -> None:
        assert said in _read(DOCS / doc)


class TestTheContributorPathsAndCommands:
    def test_install_in_the_makefile_help_names_the_flags_it_runs(self) -> None:
        makefile = _read(REPO_ROOT / "Makefile")
        recipe = re.search(r"^install:\n\tuv sync (.+)$", makefile, re.M)
        listed = re.search(
            r"make install\s+install dev deps via uv \(([^)]*)\)", makefile
        )
        assert recipe and listed
        assert listed.group(1).split() == recipe.group(1).split()

    def test_the_lock_row_of_the_scripts_readme_is_the_recipe(self) -> None:
        makefile = _read(REPO_ROOT / "Makefile")
        recipe = re.search(r"^lock:\n\t(.+)$", makefile, re.M)
        assert recipe
        row = next(
            line
            for line in _read(REPO_ROOT / "scripts" / "README.md").splitlines()
            if line.startswith("| `make lock`")
        )
        assert f"`{recipe.group(1)}`" in row

    @pytest.mark.parametrize("guide", ["CONTRIBUTING.md", "CONTRIBUTING.zh-CN.md"])
    def test_the_first_install_command_is_the_make_target(self, guide: str) -> None:
        makefile = _read(REPO_ROOT / "Makefile")
        recipe = re.search(r"^install:\n\t(.+)$", makefile, re.M)
        assert recipe
        line = next(
            row
            for row in _read(REPO_ROOT / ".github" / guide).splitlines()
            if row.startswith("uv sync")
        )
        assert line.split("#")[0].split() == recipe.group(1).split()
        assert "make install" in line

    @pytest.mark.parametrize("guide", ["CONTRIBUTING.md", "CONTRIBUTING.zh-CN.md"])
    def test_the_node_note_names_the_red_team_that_the_gate_runs(
        self, guide: str
    ) -> None:
        assert "red_team_i18n_runtime.mjs" in _read(
            REPO_ROOT / "scripts" / "ci_gate.py"
        )
        line = next(
            row
            for row in _read(REPO_ROOT / ".github" / guide).splitlines()
            if row.startswith("fnm use")
        )
        assert "red-team" in line

    def test_the_dependency_review_step_names_only_what_the_action_checks(
        self,
    ) -> None:
        import yaml

        workflow = yaml.safe_load(_read(WORKFLOWS / "dependency-review.yml"))
        step = next(
            item
            for item in workflow["jobs"]["review"]["steps"]
            if "dependency-review-action" in item.get("uses", "")
        )
        settings = step["with"]
        assert "fail-on-severity" in settings
        license_keys = {
            "allow-licenses",
            "deny-licenses",
            "allow-dependencies-licenses",
        }
        if "license" in step["name"].lower():
            assert license_keys & set(settings)

    @pytest.mark.parametrize(
        ("template", "heading"),
        [
            ("PULL_REQUEST_TEMPLATE.md", "## Touched areas"),
            ("PULL_REQUEST_TEMPLATE.zh-CN.md", "## 影响面"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_every_path_of_the_pull_request_template_exists(
        self, template: str, heading: str
    ) -> None:
        section = _section(_read(REPO_ROOT / ".github" / template), heading, "## ")
        missing: list[str] = []
        for row in section.splitlines():
            names = re.findall(r"`([^`]+)`", row)
            base = (
                names[0]
                if len(names) > 1 and names[0] == "src/ai_intervention_agent/"
                else ""
            )
            for name in names[1:] if base else names:
                path = base + name
                if not list(REPO_ROOT.glob(path.rstrip("/"))):
                    missing.append(path)
        assert missing == []


def _view_spec(app, rule: str) -> dict:
    """The YAML after the ``---`` of the docstring of the view that serves ``rule``."""
    import inspect

    import yaml

    for item in app.url_map.iter_rules():
        if item.rule == rule:
            doc = inspect.getdoc(app.view_functions[item.endpoint]) or ""
            return yaml.safe_load(doc.split("---", 1)[1]) or {}
    raise AssertionError(f"no route {rule}")


class TestTheApiTextsOfTheCountdownAndTheNotificationAnswer:
    def test_the_countdown_texts_say_what_the_validator_does(self) -> None:
        from ai_intervention_agent.web_ui_validators import (
            validate_auto_resubmit_timeout,
        )

        got = {
            value: validate_auto_resubmit_timeout(value)
            for value in (-5, 0, 1, 9, 10, 3600, 3601)
        }
        assert got == {-5: 0, 0: 0, 1: 10, 9: 10, 10: 10, 3600: 3600, 3601: 3600}
        for name in ("task.py", "feedback.py"):
            text = " ".join(_read(SRC / "web_ui_routes" / name).split())
            said = (
                "范围外的值按边界收下：1 到 9 存成 10，大于 3600 存成 3600，负数存成 0"
            )
            assert said in text, name
        notification = " ".join(
            _read(SRC / "web_ui_routes" / "notification.py").split()
        )
        assert (
            "范围外的正数按边界收下（1 到 9 存成 10，大于 3600 存成 3600）"
            in notification
        )

    def test_event_id_and_message_come_with_the_status_the_text_names(self) -> None:
        from unittest.mock import MagicMock, patch

        from ai_intervention_agent.web_ui import WebFeedbackUI

        ui = WebFeedbackUI(prompt="", task_id="docs", port=19877)
        ui.app.config["TESTING"] = True
        ui.limiter.enabled = False
        client = ui.app.test_client()

        module = "ai_intervention_agent.web_ui_routes.notification"
        with (
            patch(f"{module}.NOTIFICATION_AVAILABLE", True),
            patch(f"{module}.notification_manager") as manager,
        ):
            manager.config = MagicMock(
                enabled=True, bark_enabled=True, bark_device_key="key"
            )
            manager.send_notification.return_value = "evt-1"
            sent = client.post(
                "/api/notify-new-tasks", json={"count": 1, "taskIds": ["t1"]}
            ).get_json()
            manager.send_notification.return_value = None
            skipped = client.post(
                "/api/notify-new-tasks", json={"count": 1, "taskIds": ["t1"]}
            ).get_json()

        assert sent == {"status": "success", "event_id": "evt-1"}
        assert set(skipped) == {"status", "message"}
        assert skipped["status"] == "skipped"

        properties = _view_spec(ui.app, "/api/notify-new-tasks")["responses"][200][
            "schema"
        ]["properties"]
        assert "只在 status 为 success 时返回" in properties["event_id"]["description"]
        assert "只在 status 为 skipped 时返回" in properties["message"]["description"]

    def test_the_network_check_says_which_port_it_names(self) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        ui = WebFeedbackUI(prompt="", task_id="docs", port=19878)
        spec = _view_spec(ui.app, "/api/system/network-base-url-status")
        said = spec["responses"][200]["schema"]["properties"]["port"]["description"]
        assert "这个 Web UI 实际监听的端口" in said
        assert "AI_INTERVENTION_AGENT_WEB_UI_PORT" in said
        assert "AI_INTERVENTION_AGENT_WEB_UI_PORT" in _read(SRC / "service_manager.py")


class TestTheEventStreamTextsNameEveryEvent:
    def test_the_texts_name_every_event_the_stream_can_carry(self) -> None:
        from ai_intervention_agent.sse_event_schemas import EVENT_SCHEMAS
        from ai_intervention_agent.web_ui import WebFeedbackUI

        ui = WebFeedbackUI(prompt="", task_id="docs", port=19879)
        said = _view_spec(ui.app, "/api/events")["responses"][200]["description"]
        names = (*EVENT_SCHEMAS, "heartbeat")
        for name in (*names, "gap_warning"):
            assert name in said, name
        for guide in ("architecture.md", "architecture.zh-CN.md"):
            text = _read(DOCS / guide)
            for name in names:
                assert name in text, (guide, name)

    def test_the_stream_passes_each_event_on_under_its_own_name(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        from collections.abc import Iterator
        from typing import cast

        from flask import Response

        from ai_intervention_agent.web_ui import WebFeedbackUI
        from ai_intervention_agent.web_ui_routes import task as task_module

        bus = task_module._SSEBus()
        monkeypatch.setattr(task_module, "_sse_bus", bus)
        payloads = {
            "task_changed": {
                "task_id": "t",
                "old_status": None,
                "new_status": "pending",
            },
            "config_changed": {"reason": "config_file_modified", "hint": "changed"},
            "log_level_changed": {
                "old_level": "INFO",
                "new_level": "DEBUG",
                "logger": "x",
                "changed_by": "127.0.0.1",
            },
        }
        ui = WebFeedbackUI(prompt="", task_id="docs", port=19880)
        with ui.app.test_request_context("/api/events"):
            streaming = ui.app.view_functions["sse_events"]()
            assert isinstance(streaming, Response)
            try:
                chunks = cast("Iterator[str]", iter(streaming.response))
                assert next(chunks) == ": connected\n\n"
                for name, payload in payloads.items():
                    bus.emit(name, payload)
                frames = [next(chunks) for _ in payloads]
            finally:
                streaming.close()
        assert [frame.split("\n")[1] for frame in frames] == [
            f"event: {name}" for name in payloads
        ]


class TestTheSwaggerImportHappensWhereTheTextsSayIt:
    def test_the_import_runs_at_construction_and_only_when_the_switch_is_on(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        import sys

        from ai_intervention_agent.web_ui import WebFeedbackUI

        monkeypatch.delenv("AI_AGENT_ENABLE_SWAGGER", raising=False)
        monkeypatch.delitem(sys.modules, "flasgger", raising=False)
        WebFeedbackUI(prompt="", task_id="docs", port=19881)
        assert "flasgger" not in sys.modules

        monkeypatch.setenv("AI_AGENT_ENABLE_SWAGGER", "1")
        WebFeedbackUI(prompt="", task_id="docs", port=19882)
        assert "flasgger" in sys.modules

    def test_the_guides_and_the_docstring_say_so(self) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        assert "``__init__`` 才导入 ``flasgger``" in (
            WebFeedbackUI._init_swagger_lazy.__doc__ or ""
        )
        for guide in ("performance.md", "performance.zh-CN.md"):
            text = _read(DOCS / guide)
            assert "_init_swagger_lazy()" in text, guide
            assert "AI_AGENT_ENABLE_SWAGGER" in text, guide


class TestTheCountdownSyncTextsNameTheTasksItSkips:
    def test_a_task_with_its_own_countdown_keeps_it_and_the_texts_say_so(self) -> None:
        from ai_intervention_agent.task_queue import TaskQueue

        queue = TaskQueue(max_tasks=5)
        try:
            queue.add_task("own", "p", auto_resubmit_timeout=60)
            queue.add_task("default", "p", auto_resubmit_timeout=60)
            own, default = queue.get_task("own"), queue.get_task("default")
            assert own is not None
            assert default is not None
            own.auto_resubmit_timeout_explicit = True

            assert queue.update_auto_resubmit_timeout_for_all(300) == 1
            assert (own.auto_resubmit_timeout, default.auto_resubmit_timeout) == (
                60,
                300,
            )
        finally:
            queue.stop_cleanup()

        doc = TaskQueue.update_auto_resubmit_timeout_for_all.__doc__ or ""
        assert "自己指定过倒计时的任务不动" in doc
        assert "自己指定过倒计时的任务不动" in _read(SRC / "web_ui_config_sync.py")


class TestTheSubmitTextNamesWhatItDoesWithWrongTypes:
    def test_a_value_that_is_not_an_array_counts_as_no_images(self) -> None:
        # The behavior is pinned by ``tests/test_submit_json_body_r829.py``
        # (``"images": "nope"`` leaves ``[]``); this keeps the text in step.
        text = " ".join(_read(SRC / "web_ui_routes" / "feedback.py").split())
        assert "不是数组就当作没有图片" in text


class TestTheTextsNameOnlyWhatTheCodeHas:
    def test_the_connection_states_name_no_transport_that_the_code_lacks(self) -> None:
        from ai_intervention_agent.state_machine import ConnectionStatus

        doc = ConnectionStatus.__doc__ or ""
        others = [
            path
            for pattern in ("*.py", "*.js")
            for path in SRC.rglob(pattern)
            if path.name != "state_machine.py" and not path.name.endswith(".min.js")
        ]
        for transport in ("WebSocket",):
            if transport.lower() in doc.lower():
                assert any(transport.lower() in _read(path).lower() for path in others)

    def test_the_using_defaults_flag_follows_the_folder_of_the_file(
        self, tmp_path: Path
    ) -> None:
        import ai_intervention_agent.server as server

        root = Path(server.__file__).resolve().parents[2]
        assert server._is_using_default_config("") is True
        assert server._is_using_default_config(str(root / "custom.toml")) is True
        assert server._is_using_default_config(str(tmp_path / "config.toml")) is False

    def test_json_text_of_a_submit_gets_lf_and_no_edge_spaces(self) -> None:
        from ai_intervention_agent.task_queue_singleton import get_task_queue
        from ai_intervention_agent.web_ui import WebFeedbackUI

        ui = WebFeedbackUI(prompt="", task_id="docs-submit", port=19879)
        ui.app.config["TESTING"] = True
        ui.limiter.enabled = False
        object.__setattr__(ui, "shutdown_server", lambda: None)
        queue = get_task_queue()
        queue.clear_all_tasks()
        queue.add_task(
            task_id="docs-submit",
            prompt="p",
            predefined_options=[],
            auto_resubmit_timeout=300,
        )
        try:
            response = ui.app.test_client().post(
                "/api/submit",
                json={"task_id": "docs-submit", "feedback_text": "  a\r\nb\rc  "},
                environ_base={"REMOTE_ADDR": "127.0.0.1"},
            )
            assert response.status_code == 200
            task = queue.get_task("docs-submit")
            assert task is not None and task.result is not None
            assert task.result["user_input"] == "a\nb\nc"
        finally:
            queue.clear_all_tasks()
        text = " ".join(_read(SRC / "web_ui_routes" / "feedback.py").split())
        assert (
            "JSON 里的文本和表单字段一样处理：换行统一存成 LF，首尾空白被修剪" in text
        )


class TestTheMdnsSwitchWords:
    @pytest.mark.parametrize(
        "doc", ["configuration.md", "configuration.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_guide_names_every_word_that_the_switch_reads(self, doc: str) -> None:
        from ai_intervention_agent import web_ui_mdns_utils as utils

        section = _section(_read(DOCS / doc), "### `mdns`", "### ")
        words = sorted(utils._MDNS_ON_WORDS | utils._MDNS_OFF_WORDS)
        assert words, "the switch reads no words"
        missing = [
            word
            for word in words
            if f"`{word}`" not in section and f'`"{word}"`' not in section
        ]
        assert missing == []


class TestTheLocalImageTextsSayHowFarTheScanGoes:
    def test_the_texts_name_the_scan_limit_and_the_tag_size(self) -> None:
        from ai_intervention_agent import local_images

        limit = local_images._MAX_REFS_SCANNED
        text = " ".join((local_images.__doc__ or "").split())
        assert "the first :data:`_MAX_REFS_SCANNED` Markdown images" in text
        assert "later ones stay as they are" in text
        assert "each reference it could read" in text
        prepare = " ".join((local_images.prepare_prompt_images.__doc__ or "").split())
        assert "past the scan limit" in prepare
        assert "are not looked at and stay as they are" in prepare

        # The code: the first ``limit`` references are rewritten, the next ones stay.
        prompt = "![x](missing.png) " * (limit + 3)
        result = local_images.prepare_prompt_images(prompt, "task", [])
        assert result.prompt.count("image not shown") == limit
        assert result.prompt.count("](missing.png)") == 3

        # The size of a tag is counted between ``<img`` and ``>``.
        attribute = " ".join((local_images._html_attribute.__doc__ or "").split())
        assert "between ``<img`` and ``>``" in attribute
        biggest = "<img " + "x" * (local_images._MAX_IMG_TAG_CHARS - 1) + ">"
        assert local_images._IMG_TAG_RE.fullmatch(biggest)
        assert local_images._IMG_TAG_RE.fullmatch(biggest[:-1] + "x>") is None


class TestTheIpCheckTextNamesItsSwitch:
    def test_the_check_lets_everyone_in_when_the_switch_is_off(self) -> None:
        from ai_intervention_agent.web_ui_security import SecurityMixin

        class Probe(SecurityMixin):
            network_security_config = {
                "access_control_enabled": False,
                "blocked_ips": ["8.8.8.8"],
                "allowed_networks": ["127.0.0.0/8"],
            }

        probe = Probe()
        assert probe._is_ip_allowed("8.8.8.8") is True
        probe.network_security_config = {
            **probe.network_security_config,
            "access_control_enabled": True,
        }
        assert probe._is_ip_allowed("8.8.8.8") is False

        doc = SecurityMixin._is_ip_allowed.__doc__ or ""
        assert "access_control_enabled" in doc
        assert "一律放行" in doc


def _load_script(name: str):
    """``scripts/<name>.py`` as a module."""
    spec = importlib.util.spec_from_file_location(
        f"{name}_probe", REPO_ROOT / "scripts" / f"{name}.py"
    )
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class TestTheScriptTextsSayWhatTheScriptsDo:
    def test_the_perf_gate_row_names_both_ways_the_gate_fails(self) -> None:
        gate = _load_script("perf_gate")
        row = " ".join(
            _section(
                _read(REPO_ROOT / "scripts" / "README.md"),
                "- [`perf_gate.py`]",
                "- [`perf_report.py`]",
            ).split()
        )
        assert "slower than its tolerance" in row
        assert "missing from the fresh snapshot" in row

        baseline = {"a": {"median_ms": 10.0}}
        slower = gate.evaluate(current={"a": {"median_ms": 99.0}}, baseline=baseline)
        dropped = gate.evaluate(current={}, baseline=baseline)
        assert (slower["ok"], [r["verdict"] for r in slower["results"]]) == (
            False,
            ["regression"],
        )
        assert (dropped["ok"], [r["verdict"] for r in dropped["results"]]) == (
            False,
            ["dropped"],
        )

    def test_the_pseudo_locale_text_says_the_output_is_not_plain_ascii(self) -> None:
        module = _load_script("gen_pseudo_locale")
        assert not module.pseudoize("Hello world").isascii()
        text = " ".join((module.__doc__ or "").split())
        assert "不是纯 ASCII" in text
        assert "ASCII 兼容" not in text


class TestTheServerUrlSettingSaysWhatTheExtensionDoes:
    VSCODE = REPO_ROOT / "packages" / "vscode"

    def test_the_description_names_the_ignored_path_and_the_fallback(self) -> None:
        # The behavior itself is pinned by ``packages/vscode/test/server-url.test.js``.
        source = _read(self.VSCODE / "server-url.ts")
        assert "return u.origin;" in source
        assert 'export const DEFAULT_SERVER_URL = "http://localhost:8080";' in source
        assert 'if (protocol !== "http:" && protocol !== "https:")' in source

        expected = {
            "package.nls.json": (
                "A path in the address is ignored",
                "not http or https",
            ),
            "package.nls.zh-cn.json": ("地址里的路径会被忽略", "不是 http 或 https"),
            "package.nls.zh-tw.json": ("位址裡的路徑會被忽略", "不是 http 或 https"),
        }
        for name, words in expected.items():
            text = json.loads(_read(self.VSCODE / name))["config.serverUrl.description"]
            for word in words:
                assert word in text, f"{name} lacks {word!r}"
            assert text.count("http://localhost:8080") == 2, name


class TestAnOpenPageKeepsItsNotificationValues:
    """The guides say that a page that is already open needs a refresh for new values."""

    JS = SRC / "static" / "js"

    def test_the_page_loads_the_values_at_start_and_when_the_panel_opens(self) -> None:
        settings = _read(self.JS / "settings-manager.js")
        assert settings.count("await this.loadSettings()") == 2
        refresh = _section(
            settings, "  async _refreshSettingsForOpen() {", "  hideSettings() {"
        )
        assert "await this.loadSettings()" in refresh
        # The panel shows the new values; the sound and the pop-ups keep the old ones.
        assert "applySettings" not in refresh
        assert "notificationManager" not in refresh

    def test_a_changed_file_only_raises_a_toast_on_the_page(self) -> None:
        events = _read(self.JS / "multi_task.js")
        handler = events.split('source.addEventListener("config_changed"', 1)[1]
        handler = handler.split('source.addEventListener("heartbeat"', 1)[0]
        assert '_t("status.configChangedReload")' in handler
        for name in ("loadSettings", "applySettings", "updateConfig"):
            assert name not in handler, name

    def test_both_guides_say_so(self) -> None:
        for name, sentence in (
            (
                "configuration.md",
                "A page that is already open shows a toast and keeps using the old "
                "values until you refresh it.",
            ),
            ("configuration.zh-CN.md", "已经打开的页面只弹出提示，刷新后才用新值。"),
        ):
            rows = [
                line
                for line in _read(DOCS / name).splitlines()
                if line.startswith("| `notification.*`")
            ]
            assert len(rows) == 1, name
            assert sentence in rows[0], name


class TestTheServiceNameLimitIsStatedAsItIs:
    """``mdns.service_name`` must fit what ``zeroconf`` accepts; the docs say how much that is."""

    @staticmethod
    def _accepted(name: str) -> bool:
        import socket

        from zeroconf import ServiceInfo

        service_type = "_http._tcp.local."
        try:
            ServiceInfo(
                service_type,
                f"{name}.{service_type}",
                addresses=[socket.inet_aton("192.168.1.2")],
                port=8080,
                properties={},
                server="ai.local.",
            )
        except Exception:
            return False
        return True

    def test_63_bytes_in_utf_8_pass_and_more_or_a_control_character_do_not(
        self,
    ) -> None:
        assert self._accepted("a" * 63)
        assert not self._accepted("a" * 64)
        assert self._accepted("测" * 21)  # 63 bytes
        assert not self._accepted("测" * 22)  # 66 bytes
        assert not self._accepted("ab\x01cd")
        assert not self._accepted("ab\ncd")

    def test_the_guides_and_the_template_state_the_limit(self) -> None:
        for name, sentence in (
            (
                "configuration.md",
                "At most 63 bytes in UTF-8, and no control characters; otherwise "
                "mDNS is not published and the agent logs a warning",
            ),
            (
                "configuration.zh-CN.md",
                "按 UTF-8 计最多 63 字节，不能含控制字符；否则不发布 mDNS，只记一条警告",
            ),
        ):
            rows = [
                line
                for line in _read(DOCS / name).splitlines()
                if line.startswith("| `service_name`")
            ]
            assert len(rows) == 1, name
            assert sentence in rows[0], name
        template = _read(REPO_ROOT / "config.toml.default")
        assert "按 UTF-8 计最多 63 字节，不能含控制字符，否则不发布 mDNS" in template
        assert "At most 63 bytes in UTF-8 and no control characters" in template

    def test_a_refused_name_logs_a_warning_that_names_the_setting(self) -> None:
        source = _read(SRC / "web_ui_mdns.py")
        assert (
            "mdns.service_name 按 UTF-8 计不能超过 63 字节，也不能含控制字符" in source
        )


class TestTheCountdownRangeIsStatedWithItsFloor:
    """A positive countdown below 10 is raised to 10 on load; the docs say so."""

    def test_the_config_model_raises_a_small_positive_value_to_ten(self) -> None:
        from ai_intervention_agent.shared_types import FeedbackSectionConfig

        def saved(value: int) -> int:
            return FeedbackSectionConfig(frontend_countdown=value).frontend_countdown

        values = (0, -5, 1, 9, 10, 3600, 4000)
        assert [saved(value) for value in values] == [0, 0, 10, 10, 10, 3600, 3600]

    def test_both_guides_and_the_template_say_so(self) -> None:
        for name, sentence in (
            ("configuration.md", "(a positive value below 10 is raised to 10)"),
            ("configuration.zh-CN.md", "（小于 10 的正数按 10 处理）"),
        ):
            rows = [
                line
                for line in _read(DOCS / name).splitlines()
                if line.startswith("| `frontend_countdown`")
            ]
            assert len(rows) == 1, name
            assert sentence in rows[0], name
        template = _read(REPO_ROOT / "config.toml.default")
        assert (
            "range [10, 3600] (a positive value below 10 becomes 10), 0=off" in template
        )
