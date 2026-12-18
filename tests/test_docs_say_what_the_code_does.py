"""Facts that the docs state about the running server stay true.

A read-through of the docs against the code found statements that the code did not back: a
middleware chain of four where six run, the limits of the loop fields, the job order of the
release workflow, the folders the skill picker scans, which channels send a notification, how
many countdown extensions a task gets, the words that the mDNS switch reads, and more.
Each test below reads the value from the Rust sources of the server or the page (a constant, a
list or a log line), from the workflow or from a config file. It checks that the docs say the
same thing, in both languages.
Facts about the Python code that no longer exists are not checked here.
`docs/rust-rewrite/cutover/tests-done-a.tsv` says where each of them went.
"""

from __future__ import annotations

import importlib.util
import json
import re
import subprocess
import tomllib
from pathlib import Path

import pytest
import yaml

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


RUST = REPO_ROOT / "crates" / "ai-intervention-agent" / "src"
UI = REPO_ROOT / "crates" / "aiia-ui" / "src"


def _rust_number(path: Path, name: str) -> int:
    """The value of the integer constant ``name`` in a Rust source."""
    found = re.search(rf"\bconst {name}\s*:\s*\w+\s*=\s*(\d+);", _read(path))
    assert found, f"{path.name} has no integer constant {name}"
    return int(found.group(1))


def _rust_strings(path: Path, name: str) -> list[str]:
    """The text literals of the array constant ``name`` in a Rust source."""
    found = re.search(rf"\bconst {name}\b[^=]*=\s*\[(.*?)\];", _read(path), re.S)
    assert found, f"{path.name} has no array constant {name}"
    return re.findall(r'"([^"]*)"', found.group(1))


def _extend_quotas() -> tuple[int, int]:
    """The typing quota and the manual quota of the countdown extensions, as the server has them."""
    view = RUST / "web" / "task_view.rs"
    return (
        _rust_number(view, "COUNTDOWN_TYPING_EXTENDS_MAX"),
        _rust_number(view, "COUNTDOWN_EXTENDS_MAX"),
    )


@pytest.fixture(scope="module")
def live_middleware() -> list[str]:
    """Class names of the middleware that the server runs, in the order of the stack."""
    names = _rust_strings(RUST / "mcp" / "protocol.rs", "MIDDLEWARE")
    assert names, "the server names no middleware"
    return names


class TestTheMiddlewareChain:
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
        constants = RUST / "constants.rs"
        loop_id = _rust_number(constants, "LOOP_ID_MAX_LENGTH")
        loop_label = _rust_number(constants, "LOOP_LABEL_MAX_LENGTH")
        loop_text = _rust_number(constants, "LOOP_TEXT_MAX_LENGTH")
        header_label = _rust_number(constants, "HEADER_LABEL_MAX_LENGTH")

        text = _read(DOCS / doc)
        loop_row = next(
            ln for ln in text.splitlines() if "`loop_id`" in ln and ln.startswith("|")
        )
        assert f"`loop_id` {loop_id}" in loop_row
        assert str(loop_label) in loop_row
        assert str(loop_text) in loop_row
        header_row = next(
            ln
            for ln in text.splitlines()
            if "`header_label`" in ln and ln.startswith("|")
        )
        assert str(header_label) in header_row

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
        typing_max, manual_max = _extend_quotas()

        text = _read(DOCS / doc)
        assert typing_said.format(typing=typing_max) in text
        assert manual_said.format(manual=manual_max) in text


class TestTheEnvironmentOverrides:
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
        source = _read(RUST / "config" / "paths.rs")
        loop = re.search(
            r"let env_dirs: Vec<PathBuf> = \[([^\]]*)\]\s*\.iter\(\)", source
        )
        assert loop, (
            "the code no longer builds its folders from a list of variable names"
        )
        names = re.findall(r'"([A-Z][A-Z_]+)"', loop.group(1))
        assert len(names) >= 5, names
        text = _read(DOCS / doc)
        window = text[text.index(f"`{names[0]}`") :][:300]
        assert [name for name in names if f"`{name}`" not in window] == []


class TestTheLanguageVariable:
    """The variable reaches the push titles and ``--print-config``. The page ignores it."""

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


class TestTheArchitectureDiagram:
    def test_the_task_queue_does_not_call_the_notification_manager(self) -> None:
        files = sorted((RUST / "tasks").glob("*.rs"))
        assert files, "the task queue has no source files"
        for path in files:
            source = _read(path)
            assert not re.search(r"\bnotify::", source), path.name
            assert "send_notification" not in source, path.name

    def test_the_mcp_server_sends_the_new_task_notification(self) -> None:
        source = _read(RUST / "mcp" / "feedback.rs")
        assert "notifier.new_task(&NewTask {" in source
        assert "event=task.notified" in source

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
        source = _read(RUST / "notify" / "manager.rs")
        found = re.search(r"\bconst SENDING_TYPES\b[^=]*=\s*\[(.*?)\];", source, re.S)
        assert found, "the manager no longer names the channels that send"
        sending = sorted(re.findall(r"NotificationType::(\w+)", found.group(1)))
        assert sending == ["Bark", "System"]

    @pytest.mark.parametrize(
        "key", ["web_notification_data", "sound_notification_data"]
    )
    def test_nothing_reads_what_the_web_and_sound_channels_write(
        self, key: str
    ) -> None:
        """The page shows its own notification and plays its own sound: the server only writes the key."""
        write = re.compile(rf'with_metadata\(\s*\w+,\s*"{key}"')
        read = re.compile(
            rf"""\.get\(\s*["']{key}["']|\[\s*["']{key}["']\s*\](?!\s*=)|\.{key}\b"""
        )
        sources = [
            *(REPO_ROOT / "crates").glob("*/src/**/*.rs"),
            *SRC.rglob("*.js"),
            *SRC.rglob("*.html"),
        ]
        writes = 0
        reads: list[str] = []
        for path in sources:
            for number, line in enumerate(_read(path).splitlines(), 1):
                writes += bool(write.search(line))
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
        assert 'checkbox.set_type("checkbox")' in _read(UI / "options_view.rs")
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
        source = _read(RUST / "skills" / "roots.rs")
        block = re.search(r"\bconst AUTO_LOCATIONS\b[^=]*=\s*\[(.*?)\];", source, re.S)
        assert block, "the code no longer names the folders that auto scans"
        places = re.findall(r'\(Scope::\w+,\s*"([^"]+)"\)', block.group(1))
        assert places, "no folder is listed for auto"
        roots = {where.split("/", 1)[0] for where in places}
        paragraph = _read(DOCS / doc).split(marker, 1)[1].split("\n\n", 1)[0]
        missing = sorted(root for root in roots if f"`{root}`" not in paragraph)
        assert not missing, (
            f'{doc} does not name {missing}, which skill_dirs = ["auto"] scans'
        )


class TestTheConfigFileMigration:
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
        source = _read(RUST / "mcp" / "feedback.rs")
        events = ("task.created", "task.notified", "task.completed", "task.failed")
        for event in events:
            logged = re.search(rf'"(?:event=)?{re.escape(event)}[" ]', source)
            assert logged, f"the server no longer logs {event!r}"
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


class TestTheRoutesThatTakeTheApiToken:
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
        "twine check",
        "npm ci",
        "cargo-audit audit",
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
            if row.startswith("4. **Build (wheels + VSIX)**")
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


class TestTheRecoveryPageOnAPartialUpload:
    """A re-run of a publish job helps only when its registry holds nothing, and the page says so."""

    DOCS_OF_THE_PAGE = ("release-recovery.md", "release-recovery.zh-CN.md")

    def test_the_workflow_does_not_skip_files_that_pypi_already_has(self) -> None:
        # The page says that a re-run fails after a partial upload. With `skip-existing` it
        # would finish the set instead, and the page would be wrong.
        assert "skip-existing" not in _read(WORKFLOWS / "release.yml")

    @pytest.mark.parametrize("doc", DOCS_OF_THE_PAGE, ids=["en", "zh-CN"])
    def test_the_page_names_the_registry_addresses_of_the_real_package(
        self, doc: str
    ) -> None:
        recipe = tomllib.loads(
            _read(REPO_ROOT / "packaging" / "pypi" / "pyproject.toml")
        )
        manifest = json.loads(_read(REPO_ROOT / "packages" / "vscode" / "package.json"))
        pypi = f"https://pypi.org/pypi/{recipe['project']['name']}/X.Y.Z/json"
        open_vsx = (
            f"https://open-vsx.org/api/{manifest['publisher']}/{manifest['name']}/X.Y.Z"
        )
        text = _read(DOCS / doc)
        assert pypi in text
        assert open_vsx in text

    @pytest.mark.parametrize(
        ("doc", "said"),
        [
            (
                "release-recovery.md",
                "A re-run of a publish job helps only when its registry holds nothing for the version.",
            ),
            (
                "release-recovery.zh-CN.md",
                "重跑某个发布 job，只有在对应的注册表里还没有这个版本的任何东西时才有用。",
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_page_says_when_a_re_run_helps(self, doc: str, said: str) -> None:
        assert said in _read(DOCS / doc)

    # The words of the two pages that the guards below look for, section by section. The section
    # of each page runs from `start` to `end`.
    REGISTRY_PAGES = [
        pytest.param(
            {
                "doc": "release-recovery.md",
                "start": "## Build passed",
                "end": "## All publish",
                "pypi": "If the PyPI job is red",
                "open_vsx": "If the Open VSX job is red",
                "answers_404": "**Open VSX answers 404**",
                "answers_200": "**It answers 200**",
                "answer_404_does": "run that job again alone (see **To run one job** below), or publish by hand (below)",
                "answer_200_does": "the VSIX is there, and nothing is left to do.",
                "pypi_first": "Decide for PyPI first, because a partial upload there ends the release number.",
                "yank_then_bump": "yank the version as its bullet says, bump the patch and tag again",
                "both": "**Both jobs red.**",
                "one_job": "**To run one job.**",
                "one_job_ref": "**To run one job**",
                "manual": "**Manual Open VSX**",
                "bump": "bump the patch",
                "no_rerun": "Do not re-run the Open VSX job",
                "pypi_none_rerun_hits_open_vsx": "the Open VSX job too",
            },
            id="en",
        ),
        pytest.param(
            {
                "doc": "release-recovery.zh-CN.md",
                "start": "## Build 成功",
                "end": "## Publish 全绿",
                "pypi": "如果 PyPI 的 job 红了",
                "open_vsx": "如果 Open VSX 的 job 红了",
                "answers_404": "**Open VSX 回 404**",
                "answers_200": "**回 200**",
                "answer_404_does": "单独重跑那个 job（见下面的 **单独重跑一个 job**），或者手动发布（见下）",
                "answer_200_does": "VSIX 已经在那里，不用再做什么。",
                "pypi_first": "先定 PyPI 的事，因为那里的部分上传会让这个版本号作废。",
                "yank_then_bump": "按它的条目撤回（yank）这个版本，bump 下一个 patch，重新打 tag",
                "both": "**两个 job 都红了。**",
                "one_job": "**单独重跑一个 job。**",
                "one_job_ref": "**单独重跑一个 job**",
                "manual": "**手动发 Open VSX**",
                "bump": "bump 下一个 patch",
                "no_rerun": "不要重跑 Open VSX 的 job",
                "pypi_none_rerun_hits_open_vsx": "Open VSX 的也在内",
            },
            id="zh-CN",
        ),
    ]

    @pytest.mark.parametrize("page", REGISTRY_PAGES)
    def test_the_page_handles_the_two_registries_apart(self, page: dict) -> None:
        # The two publish jobs run side by side. A red Open VSX job next to a green PyPI job is
        # a case of its own: the PyPI bullets (a Release by hand, a yank) must not apply to it.
        section = _section(_read(DOCS / page["doc"]), page["start"], page["end"])
        assert section.index(page["pypi"]) < section.index(page["open_vsx"])
        pypi_part, open_vsx_part = section.split(page["open_vsx"], 1)
        assert "Yank" in pypi_part or "yank" in pypi_part
        assert "gh run rerun <run-id> --failed" in pypi_part
        bullets = open_vsx_part.split(page["both"], 1)[0]
        assert "yank" not in bullets.lower()

    @pytest.mark.parametrize("page", REGISTRY_PAGES)
    def test_the_page_gives_the_advice_for_each_answer_of_open_vsx(
        self, page: dict
    ) -> None:
        # Deleting the whole Open VSX bullet left the guard above green once. The 404 advice
        # (run the one job again, or publish by hand) and the 200 advice must stay.
        section = _section(_read(DOCS / page["doc"]), page["start"], page["end"])
        open_vsx_part = section.split(page["open_vsx"], 1)[1]
        bullets = open_vsx_part.split(page["both"], 1)[0]
        assert page["answers_404"] in bullets
        assert page["answers_200"] in bullets
        assert page["one_job_ref"] in bullets
        # The marker alone left the guard green when the advice after it was reversed ("run that
        # job again alone" after an answer of 200). The sentences are pinned too.
        assert page["answer_404_does"] in bullets
        assert page["answer_200_does"] in bullets

    @pytest.mark.parametrize("page", REGISTRY_PAGES)
    def test_the_page_decides_two_red_jobs_by_pypi_first(self, page: dict) -> None:
        # Both publish jobs can be red at once. The advice of each registry alone then
        # disagrees: a yank and a bump for PyPI against a re-run or a hand publish for Open VSX.
        section = _section(_read(DOCS / page["doc"]), page["start"], page["end"])
        both = section.index(page["both"])
        assert section.index(page["open_vsx"]) < both < section.index(page["one_job"])
        assert section.index(page["one_job"]) < section.index(page["manual"])
        paragraph = section[both : section.index(page["one_job"])]
        assert page["pypi_first"] in paragraph
        assert page["yank_then_bump"] in paragraph
        assert page["bump"] in paragraph
        assert page["no_rerun"] in paragraph
        assert "VSIX" in paragraph

    @pytest.mark.parametrize("page", REGISTRY_PAGES)
    def test_the_page_shows_how_to_run_one_job(self, page: dict) -> None:
        # `--failed` runs every red job, so the PyPI bullet must say that it takes the Open VSX
        # job too, and the page must show how to run one job.
        section = _section(_read(DOCS / page["doc"]), page["start"], page["end"])
        pypi_part = section.split(page["open_vsx"], 1)[0]
        assert page["pypi_none_rerun_hits_open_vsx"] in pypi_part
        one_job = section.split(page["one_job"], 1)[1].split(page["manual"], 1)[0]
        assert (
            "gh run view <run-id> --json jobs --jq '.jobs[] | {name, databaseId}'"
            in one_job
        )
        assert "gh run rerun <run-id> --job <job-id>" in one_job

    @pytest.mark.parametrize(
        ("doc", "start", "end"),
        [
            ("release-recovery.md", "## Build passed", "## All publish"),
            ("release-recovery.zh-CN.md", "## Build 成功", "## Publish 全绿"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_page_checks_for_a_release_before_it_makes_one(
        self, doc: str, start: str, end: str
    ) -> None:
        section = _section(_read(DOCS / doc), start, end)
        assert "gh release view vX.Y.Z" in section

    @pytest.mark.parametrize("doc", DOCS_OF_THE_PAGE, ids=["en", "zh-CN"])
    def test_the_page_says_the_macos_tags_are_not_pinned_while_they_are_not(
        self, doc: str
    ) -> None:
        # The wheel-set check takes any macOS deployment target until a run on a runner shows
        # the real tags. The first-run section says so, and tells the reader to pin the tags
        # then. The guard goes both ways, so that pinning the tags needs only the edit of the
        # workflow and of the page, and not an edit of this test: while the wildcards are in
        # the workflow the page must name them, and once they are gone the page must not.
        workflow = _read(WORKFLOWS / "release.yml")
        text = _read(DOCS / doc)
        wildcards = ("macosx_*_arm64", "macosx_*_x86_64")
        in_workflow = [pattern in workflow for pattern in wildcards]
        in_text = [pattern in text for pattern in wildcards]
        assert all(in_workflow) or not any(in_workflow), (
            "release.yml pins one macOS tag and leaves the other open: pin both or none"
        )
        if all(in_workflow):
            assert all(in_text), (
                f"release.yml takes any macOS tag, but {doc} does not say so"
            )
            # The page tells the reader where the real names are: the line `ls -l dist` in the
            # log of the Build job, and the artifact of the macOS arm64 wheel.
            assert "ls -l dist" in workflow
            assert "wheel-${{ matrix.name }}" in workflow
            assert "ls -l dist" in text, f"{doc} does not say where the names are"
            assert "gh run download <run-id> --name wheel-macos-arm64" in text
        else:
            assert not any(in_text), (
                f"release.yml pins the macOS tags: drop the paragraph about them in {doc}"
            )

    def test_the_checklist_yanks_a_partial_set_like_the_recovery_page(self) -> None:
        section = _section(
            _read(DOCS / "release-checklist.md"),
            "## 8. If a published release is bad",
            "## ",
        )
        assert "only some of the five wheels" in section
        assert "release-recovery.md#build-passed-a-publish-job-failed" in section

    @pytest.mark.parametrize(
        ("doc", "start", "end"),
        [
            ("release-recovery.md", "## Build passed", "## All publish"),
            ("release-recovery.zh-CN.md", "## Build 成功", "## Publish 全绿"),
        ],
        ids=["en", "zh-CN"],
    )
    def test_the_page_tells_the_reader_to_look_before_a_re_run(
        self, doc: str, start: str, end: str
    ) -> None:
        section = _section(_read(DOCS / doc), start, end)
        look = section.index("curl -fsS https://pypi.org/pypi/")
        rerun = section.index("gh run rerun <run-id> --failed")
        assert look < rerun, (
            "the page must say how to look before it says how to re-run"
        )


class TestTheLogLineOfAFailedNotification:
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
        status = REPO_ROOT / "crates" / "aiia-ui-core" / "src" / "status.rs"
        assert _rust_number(status, "ERROR_TOAST_MS") == 6000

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
        "lint": [
            "cargo fmt --all",
            "cargo clippy --workspace --all-targets -- -D warnings",
            "uv run --frozen ruff format .",
            "uv run --frozen ruff check .",
            "uv run --frozen ty check .",
        ],
        "test": ["cargo test --workspace --no-fail-fast", "uv run --frozen pytest -q"],
        "dependency-audit": [
            "uv run --frozen python scripts/dependency_audit.py --gate local",
            "cargo audit --no-yanked",
            "uv run --frozen python scripts/yanked_crates.py",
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
                assert f"`{command}`" in row, row

    def test_the_ci_row_lists_every_cargo_command_in_the_order_of_the_recipe(
        self,
    ) -> None:
        cargo = [
            line
            for line in self._recipe("ci")
            if re.match(r'(?:RUSTDOCFLAGS="-D warnings" )?cargo ', line)
        ]
        assert any("--target x86_64-pc-windows-gnu" in line for line in cargo)
        assert any(
            line.startswith("cargo clippy")
            and "--target wasm32-unknown-unknown" in line
            for line in cargo
        )
        assert sum("cargo doc " in line for line in cargo) == 2
        readme = _read(REPO_ROOT / "scripts" / "README.md")
        row = next(
            line for line in readme.splitlines() if line.startswith("| `make ci` |")
        )
        for command in cargo:
            assert f"`{command}`" in row, f"the make ci row lacks {command!r}"
        positions = [row.index(f"`{command}`") for command in cargo]
        assert positions == sorted(positions), row

    def test_the_scripts_readme_says_what_the_windows_clippy_of_make_ci_needs(
        self,
    ) -> None:
        readme = _read(REPO_ROOT / "scripts" / "README.md")
        assert "`x86_64-pc-windows-gnu` target and a mingw-w64 C compiler" in readme


class TestTheClippyJobChecksTheWasm32CodeAndTheDocs:
    """The host build reads none of the code behind ``cfg(target_arch = "wasm32")``.

    The Lottie probe is empty on the host, and the page crates only build for wasm32. So the clippy job
    of test.yml and the ``ci`` recipe of the Makefile lint those crates with a wasm32 target, and run
    rustdoc with warnings denied, for the host and for wasm32. The tests below keep the job, the recipe
    and the docs in step.
    """

    EXCLUDES = "--exclude ai-intervention-agent --exclude aiia-contract --exclude xtask"
    DOC_FLAGS = 'RUSTDOCFLAGS="-D warnings" '
    WASM32_CLIPPY = (
        f"cargo clippy --workspace {EXCLUDES} --target wasm32-unknown-unknown "
        "--lib -- -D warnings"
    )
    HOST_DOC = "cargo doc --workspace --no-deps --document-private-items"
    WASM32_DOC = (
        f"cargo doc --workspace {EXCLUDES} --target wasm32-unknown-unknown "
        "--no-deps --document-private-items"
    )

    @staticmethod
    def _steps() -> list[dict]:
        text = _read(WORKFLOWS / "test.yml")
        return yaml.safe_load(text)["jobs"]["clippy"]["steps"]

    def test_the_job_lints_and_documents_the_wasm32_crates(self) -> None:
        by_command = {step["run"]: step for step in self._steps() if "run" in step}
        assert self.WASM32_CLIPPY in by_command
        for command in (self.HOST_DOC, self.WASM32_DOC):
            assert command in by_command, command
            env = by_command[command].get("env", {})
            assert env.get("RUSTDOCFLAGS") == "-D warnings", command

    def test_the_ci_recipe_runs_the_commands_of_the_job_in_the_same_order(
        self,
    ) -> None:
        recipe = TestTheMakefileEquivalents._recipe("ci")
        in_recipe = [
            line
            for line in recipe
            if re.match(rf"(?:{re.escape(self.DOC_FLAGS)})?cargo (clippy|doc) ", line)
        ]
        for line in in_recipe:
            if "cargo doc " in line:
                assert line.startswith(self.DOC_FLAGS), line
        in_job = [
            step["run"]
            for step in self._steps()
            if step.get("run", "").startswith(("cargo clippy", "cargo doc"))
        ]
        assert [line.removeprefix(self.DOC_FLAGS) for line in in_recipe] == in_job

    @pytest.mark.parametrize(
        ("name", "doc_sentence"),
        [
            (
                "workflow.md",
                "`{host}`, and the same command with `{wasm32}` added",
            ),
            (
                "workflow.zh-CN.md",
                "`{host}`；页面 crate 再加上 `{wasm32}`，同样跑一遍",
            ),
        ],
    )
    def test_the_workflow_doc_lists_the_commands(
        self, name: str, doc_sentence: str
    ) -> None:
        # The docs spell out the wasm32 rustdoc command as the host command plus the excludes and the
        # target, so the sentence that does that is pinned whole, in both languages.
        doc = _read(DOCS / name)
        assert f"`{self.WASM32_CLIPPY}`" in doc
        sentence = doc_sentence.format(
            host=f"{self.DOC_FLAGS}{self.HOST_DOC}",
            wasm32=f"{self.EXCLUDES} --target wasm32-unknown-unknown",
        )
        assert sentence in doc

    @pytest.mark.parametrize(
        ("name", "phrases"),
        [
            (
                "contributor-guide-invariant-tests.md",
                [
                    "CI also lints the page crates for wasm32 and builds the docs of the host "
                    "and of wasm32 with warnings denied"
                ],
            ),
            (
                "contributor-guide-invariant-tests.zh-CN.md",
                [
                    "CI 还会为 wasm32 检查",
                    "以“警告即失败”构建本机目标和 wasm32 目标的文档",
                ],
            ),
        ],
    )
    def test_the_contributor_guides_say_that_ci_lints_and_documents_the_wasm32_code(
        self, name: str, phrases: list[str]
    ) -> None:
        text = " ".join(_read(DOCS / name).split())  # the guides wrap their lines
        for phrase in phrases:
            assert phrase in text, phrase

    @pytest.mark.parametrize(
        ("name", "phrase"),
        [
            ("release-recovery.md", "rustdoc (for the host and for wasm32)"),
            ("release-recovery.zh-CN.md", "rustdoc（本机目标和 wasm32 目标）"),
            ("release-checklist.md", "rustdoc for the host and wasm32"),
        ],
    )
    def test_the_release_docs_name_rustdoc_among_the_checks(
        self, name: str, phrase: str
    ) -> None:
        assert phrase in _read(DOCS / name)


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
        source = _read(RUST / "tasks" / "schemas.rs")
        assert re.search(r"^pub const EVENT_SCHEMAS\b", source, re.M)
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


class TestTheProductPages:
    PAGES = {"en": DOCS / "product.md", "zh-CN": DOCS / "product.zh-CN.md"}
    WEB_LOCALES = SRC / "static" / "locales"
    PANEL = REPO_ROOT / "packages" / "vscode"

    def test_no_screen_can_add_time_by_hand(self) -> None:
        page = {path: _read(path) for path in sorted(UI.rglob("*.rs"))}
        assert any("ExtendReason::Typing" in text for text in page.values())
        by_hand = [p.name for p, text in page.items() if "ExtendReason::Manual" in text]
        assert by_hand == []
        panel = _read(self.PANEL / "webview-ui.js")
        assert re.search(r"""reason:\s*['"]typing['"]""", panel), "webview-ui.js"
        assert not re.search(r"""reason:\s*['"]manual['"]""", panel), "webview-ui.js"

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
        typing_max, manual_max = _extend_quotas()

        page = _read(self.PAGES[language])
        for piece in pieces:
            said = piece.format(typing=typing_max, manual=manual_max)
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

    # A work note of the port quotes the old name where it describes a test of the Python page.
    QUOTED_IN_A_WORK_NOTE = ["docs/rust-rewrite/api/gap-page-c.md"]

    def test_no_text_calls_it_the_feedback_box(self) -> None:
        files = [
            *DOCS.rglob("*.md"),
            REPO_ROOT / "README.md",
            REPO_ROOT / "README.zh-CN.md",
            REPO_ROOT / "config.toml.default",
            REPO_ROOT / "packages" / "vscode" / "README.md",
            REPO_ROOT / "packages" / "vscode" / "README.zh-CN.md",
            *sorted((RUST / "skills").glob("*.rs")),
            RUST / "web" / "routes" / "skills.rs",
            *(SRC / "static" / "locales").glob("*.json"),
        ]
        found = [
            path.relative_to(REPO_ROOT).as_posix()
            for path in files
            if re.search(r"feedback box|反馈输入框", _read(path), re.I)
        ]
        assert [p for p in found if p not in self.QUOTED_IN_A_WORK_NOTE] == [], found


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
        guard = re.compile(
            r"\bmobile_vibrate\s*&&\s*self\.hosts\.page\.can_vibrate\(\)"
        )
        sites = {
            path.name: len(guard.findall(_read(path)))
            for path in sorted((UI / "notifications").glob("*.rs"))
        }
        assert {name: n for name, n in sites.items() if n} == {
            "deliver.rs": 1,
            "sound.rs": 1,
        }

    def _comment_block_above(self, key: str) -> str:
        lines = _read(self.TEMPLATE).splitlines()
        index = next(i for i, line in enumerate(lines) if line.startswith(f"{key} ="))
        block: list[str] = []
        while index > 0 and lines[index - 1].startswith("#"):
            index -= 1
            block.insert(0, lines[index])
        return "\n".join(block)

    def test_the_ttl_comment_says_what_zero_does(self) -> None:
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

    @pytest.mark.parametrize(
        "doc", ["performance.md", "performance.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_performance_guide_names_the_files_the_worker_keeps_for_the_offline_page(
        self, doc: str
    ) -> None:
        worker = _read(SRC / "static" / "js" / "notification-service-worker.js")
        match = re.search(r"const OFFLINE_ASSET_URLS = \[([^\]]*)\]", worker)
        assert match, "the service worker does not list the files of the offline page"
        urls = re.findall(r"'([^']+)'", match.group(1))
        assert urls, "the list of the files of the offline page is empty"
        row = "| `OFFLINE_ASSET_URLS` | " + ", ".join(f"`{url}`" for url in urls) + " |"
        assert row in _read(DOCS / doc)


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


class TestPredefinedOptionsAsRead:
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
        assert "red_team_i18n_runtime.mjs" in _read(WORKFLOWS / "test.yml")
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


class TestTheMdnsSwitchWords:
    @pytest.mark.parametrize(
        "doc", ["configuration.md", "configuration.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_guide_names_every_word_that_the_switch_reads(self, doc: str) -> None:
        utils = RUST / "service" / "mdns" / "utils.rs"
        section = _section(_read(DOCS / doc), "### `mdns`", "### ")
        words = sorted(
            _rust_strings(utils, "ON_WORDS") + _rust_strings(utils, "OFF_WORDS")
        )
        assert words, "the switch reads no words"
        missing = [
            word
            for word in words
            if f"`{word}`" not in section and f'`"{word}"`' not in section
        ]
        assert missing == []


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
        source = _read(RUST / "service" / "mdns" / "lifecycle.rs")
        assert (
            "mdns.service_name 按 UTF-8 计不能超过 63 字节，也不能含控制字符" in source
        )


class TestTheCountdownRangeIsStatedWithItsFloor:
    """A positive countdown below 10 is raised to 10 on load; the docs say so."""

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


class TestTheReadmesTellAWindowsBuilderAboutNasm:
    """On Windows x86-64 with MSVC, aws-lc needs NASM or its prebuilt objects.

    The release workflow sets `AWS_LC_SYS_PREBUILT_NASM=1` for the wheel legs, because the
    runner image has no NASM. A reader who builds from source on Windows meets the same
    failure, so both READMEs name the variable that the workflow sets.
    """

    def test_the_workflow_sets_the_variable_for_the_wheel_step(self) -> None:
        workflow = yaml.safe_load(_read(WORKFLOWS / "release.yml"))
        steps = workflow["jobs"]["wheels"]["steps"]
        built = [s for s in steps if s.get("name") == "构建 wheel（maturin）"]
        assert len(built) == 1
        assert built[0]["env"]["AWS_LC_SYS_PREBUILT_NASM"] == "1"

    @pytest.mark.parametrize("name", ["README.md", "README.zh-CN.md"])
    def test_both_readmes_name_the_variable_and_the_tool(self, name: str) -> None:
        text = _read(REPO_ROOT / name)
        assert "AWS_LC_SYS_PREBUILT_NASM=1" in text
        assert "NASM" in text
        assert "https://www.nasm.us/" in text

    @pytest.mark.parametrize(
        ("name", "said"),
        [
            (
                "README.md",
                (
                    "needs [NASM](https://www.nasm.us/) on `PATH`",
                    "When NASM is not installed, set `AWS_LC_SYS_PREBUILT_NASM=1` before `cargo install`",
                    '`$env:AWS_LC_SYS_PREBUILT_NASM = "1"`',
                    "`set AWS_LC_SYS_PREBUILT_NASM=1`",
                ),
            ),
            (
                "README.zh-CN.md",
                (
                    "`aws-lc-sys`）需要 `PATH` 里有 [NASM](https://www.nasm.us/)",
                    "没装 NASM 时，在 `cargo install` 之前设置 `AWS_LC_SYS_PREBUILT_NASM=1`",
                    '`$env:AWS_LC_SYS_PREBUILT_NASM = "1"`',
                    "`set AWS_LC_SYS_PREBUILT_NASM=1`",
                ),
            ),
        ],
        ids=["en", "zh-CN"],
    )
    def test_both_readmes_say_when_it_is_needed_and_how_to_set_it(
        self, name: str, said: tuple[str, ...]
    ) -> None:
        # A substring check on the variable alone stayed green when a README said that NASM is
        # not needed. The sentences are pinned, with the set command of each Windows shell.
        text = _read(REPO_ROOT / name)
        for sentence in said:
            assert sentence in text, f"{name} lost: {sentence}"
