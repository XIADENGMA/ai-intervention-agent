"""Facts that the docs state about the running code stay true.

A read-through of the docs against the code found statements that the code did not back: a
middleware chain of four where six run, the limits of the loop fields, the job order of the
release workflow, what a bad environment value does, and the folders the skill picker scans.
Each test below reads the value from the code (or from the workflow) and checks that the docs
say the same thing, in both languages.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
DOCS = REPO_ROOT / "docs"
WORKFLOWS = REPO_ROOT / ".github" / "workflows"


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
        for event in ("task.created", "task.notified", "task.completed"):
            assert f'"{event}"' in source
        for doc in ("mcp_tools.md", "mcp_tools.zh-CN.md"):
            text = _read(DOCS / doc)
            for line in (
                "Created interactive feedback task",
                "Waiting for human feedback on task",
                "Received human feedback for task",
            ):
                assert line in text, f"{doc} no longer names the progress line {line!r}"
                assert line in source, f"the server no longer sends {line!r}"
