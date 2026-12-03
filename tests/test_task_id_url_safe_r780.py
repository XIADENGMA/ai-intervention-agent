"""任务 ID 须 URL 安全，且工作目录缺失时仍能建任务。

``_generate_task_id`` 清洗目录前缀；缺失 cwd 时前缀为 ``task``。Python、Bark、
Web UI、VS Code 拼 URL 时对 ID 编码。Web UI 子进程显式 ``instance_path``、
``load_dotenv=False``，避免 cwd 删除或项目 ``.env`` 泄漏。

The Rust cutover removed the Python code that this file tested. Only the front-end URL scan stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent


WEB_SOURCES = [
    *sorted(
        p
        for p in (REPO_ROOT / "src/ai_intervention_agent/static/js").glob("*.js")
        if not p.name.endswith(".min.js")
    ),
    REPO_ROOT / "packages/vscode/webview-ui.js",
]
TEMPLATE_SITE = re.compile(r"/api/tasks/\$\{([^}]*)\}")
CONCAT_SITE = re.compile(r"""["']/api/tasks/["']\s*\+\s*([^+;,]+?)\s*[+;,]""")


def _task_url_sites(source: str) -> list[str]:
    """每处 ``/api/tasks/<id>`` 里 ID 的表达式（模板字符串和字符串拼接两种写法）。"""
    return TEMPLATE_SITE.findall(source) + CONCAT_SITE.findall(source)


class TestWebFrontendsEncodeTheTaskId:
    @pytest.mark.parametrize("path", WEB_SOURCES, ids=lambda p: p.name)
    def test_every_task_url_wraps_the_id_in_encode_uri_component(
        self, path: Path
    ) -> None:
        sites = _task_url_sites(path.read_text(encoding="utf-8"))

        raw = [s for s in sites if not s.strip().startswith("encodeURIComponent(")]

        assert not raw, f"{path.name} 里这些 ID 没有编码就拼进了 URL: {raw}"


def test_the_scan_rule_itself_catches_a_missing_encoding() -> None:
    bad = 'fetch(`/api/tasks/${taskId}/submit`); fetch("/api/tasks/" + id + "/x");'
    good = (
        "fetch(`/api/tasks/${encodeURIComponent(taskId)}/submit`);"
        ' fetch("/api/tasks/" + encodeURIComponent(id) + "/x");'
    )

    assert _task_url_sites(bad) == ["taskId", "id"]
    assert _task_url_sites(good) == [
        "encodeURIComponent(taskId)",
        "encodeURIComponent(id)",
    ]
