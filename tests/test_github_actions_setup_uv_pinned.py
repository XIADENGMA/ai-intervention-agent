"""GitHub Actions 中可控 CI 噪声必须被锁住。

不固定 `version` 时，astral-sh/setup-uv 会先尝试从 uv.toml / pyproject.toml
读取 required-version；本项目没有该字段，于是远端日志会出现
`Could not determine uv version ... Falling back to latest.`。固定版本能同时减少
warning 噪声并提高 CI 可复现性。

harden-runner 会查询当前 workflow run 元数据；使用它的 workflow 至少应给
`actions: read`，避免只读 token 权限过窄时第三方审计 Action 退化出 API 噪声。

Release workflow 中未配置可选发布密钥是正常降级路径，应显示为 notice，
不能用 warning annotation 污染成功发布记录。
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = (
    ROOT / ".github" / "workflows" / "test.yml",
    ROOT / ".github" / "workflows" / "release.yml",
    ROOT / ".github" / "workflows" / "bump_version.yml",
)
HARDEN_RUNNER_WORKFLOWS = (
    ROOT / ".github" / "workflows" / "actionlint.yml",
    ROOT / ".github" / "workflows" / "bump_version.yml",
    ROOT / ".github" / "workflows" / "codeql.yml",
    ROOT / ".github" / "workflows" / "dependency-review.yml",
    ROOT / ".github" / "workflows" / "release.yml",
    ROOT / ".github" / "workflows" / "scorecard.yml",
    ROOT / ".github" / "workflows" / "test.yml",
    ROOT / ".github" / "workflows" / "vscode.yml",
)


def test_setup_uv_steps_pin_uv_version() -> None:
    for workflow in WORKFLOWS:
        text = workflow.read_text(encoding="utf-8")
        setup_uv_steps = list(
            re.finditer(
                r"uses:\s+astral-sh/setup-uv@[^\n]+\n(?P<body>(?:\s{8,}.*\n)+)", text
            )
        )

        assert setup_uv_steps, f"{workflow} 应包含 setup-uv step"
        for match in setup_uv_steps:
            body = match.group("body")
            assert re.search(r'^\s+version:\s+"0\.11\.9"\s*$', body, re.MULTILINE), (
                f"{workflow} 的 setup-uv step 必须固定 version，避免远端回退 latest"
            )


INSTALL_ACTION = "taiki-e/install-action@"
# A pinned tool is `name@<version>`: the version starts with a digit, or it is an expression such as
# `${{ steps.wasm-bindgen.outputs.version }}`. `name@latest`, `name@main` and a bare `name` take
# whatever is current at run time.
PINNED_TOOL = re.compile(r"[A-Za-z0-9_.-]+@(?:\d[0-9A-Za-z.+-]*|\$\{\{[^}]+\}\})")


def tools_that_install_action_fetches(workflow: dict) -> tuple[list[str], list[str]]:
    """All the tools that the install-action steps of a workflow name, and the ones with no pin.

    `with.tool` holds one tool, or several that are separated by commas or by lines. An
    expression may hold spaces, so a space does not separate two tools.
    """
    tools: list[str] = []
    loose: list[str] = []
    for job in (workflow.get("jobs") or {}).values():
        for step in job.get("steps") or []:
            if not str(step.get("uses", "")).startswith(INSTALL_ACTION):
                continue
            listed = str((step.get("with") or {}).get("tool", ""))
            named = [
                tool.strip() for tool in re.split(r"[,\n]+", listed) if tool.strip()
            ]
            if not named:
                loose.append("(no `tool:` input)")
            for tool in named:
                tools.append(tool)
                if not PINNED_TOOL.fullmatch(tool):
                    loose.append(tool)
    return tools, loose


def test_every_tool_that_install_action_fetches_names_a_version() -> None:
    """`tool: cargo-audit` takes the latest at run time; `tool: cargo-audit@0.23.0` does not.

    A tool of the release path must not change between two runs of the same commit.
    """
    seen = 0
    for workflow in sorted((ROOT / ".github" / "workflows").glob("*.yml")):
        tools, loose = tools_that_install_action_fetches(
            yaml.safe_load(workflow.read_text(encoding="utf-8"))
        )
        seen += len(tools)
        assert not loose, f"{workflow.name}: 没有固定版本的工具 {loose}"
    assert seen >= 3, (
        "the workflows lost their install-action steps, or this test lost its way"
    )


class TestWhatCountsAsAPinnedTool:
    @staticmethod
    def workflow(tool: str | None) -> dict:
        step: dict = {"uses": "taiki-e/install-action@0123456789abcdef # v1"}
        if tool is not None:
            step["with"] = {"tool": tool}
        return {"jobs": {"build": {"steps": [{"run": "true"}, step]}}}

    @pytest.mark.parametrize(
        "tool",
        [
            "cargo-audit@0.23.0",
            "wasm-bindgen@${{ steps.wasm-bindgen.outputs.version }}",
            "cargo-audit@0.23.0,just@1.40.0",
            "cargo-audit@0.23.0\njust@1.40.0\n",
        ],
    )
    def test_a_version_or_an_expression_is_a_pin(self, tool: str) -> None:
        tools, loose = tools_that_install_action_fetches(self.workflow(tool))
        assert tools
        assert loose == []

    @pytest.mark.parametrize(
        ("tool", "loose"),
        [
            ("cargo-audit", ["cargo-audit"]),
            ("cargo-audit@latest", ["cargo-audit@latest"]),
            ("cargo-audit@main", ["cargo-audit@main"]),
            ("cargo-audit@", ["cargo-audit@"]),
            ("cargo-audit@0.23.0,just", ["just"]),
            ("cargo-audit@0.23.0\njust@latest\n", ["just@latest"]),
            (None, ["(no `tool:` input)"]),
        ],
    )
    def test_the_rest_is_not(self, tool: str | None, loose: list[str]) -> None:
        assert tools_that_install_action_fetches(self.workflow(tool))[1] == loose

    def test_a_step_of_another_action_is_not_looked_at(self) -> None:
        workflow = {
            "jobs": {
                "a": {
                    "steps": [{"uses": "actions/checkout@abc", "with": {"tool": "x"}}]
                }
            }
        }
        assert tools_that_install_action_fetches(workflow) == ([], [])


def test_harden_runner_workflows_grant_actions_read() -> None:
    for workflow in HARDEN_RUNNER_WORKFLOWS:
        text = workflow.read_text(encoding="utf-8")
        assert "step-security/harden-runner@" in text, (
            f"{workflow} 应包含 harden-runner"
        )
        assert re.search(r"^\s+actions:\s+read\s*$", text, re.MULTILINE), (
            f"{workflow} 使用 harden-runner 时应授予 actions: read，"
            "避免 run metadata 查询退化为有噪声的 API 路径"
        )


def test_release_optional_open_vsx_skip_uses_notice_not_warning() -> None:
    text = (ROOT / ".github" / "workflows" / "release.yml").read_text(encoding="utf-8")
    assert "::warning::OPEN_VSX_TOKEN 未配置" not in text
    assert "::notice::OPEN_VSX_TOKEN 未配置" in text
