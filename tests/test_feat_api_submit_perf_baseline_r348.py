"""``/api/submit`` POST 响应时间 perf baseline。

Web UI 反馈提交主路径。锁定延迟上限，防止 markdown 处理、task_queue
写锁等待或同步 I/O 渗入 hot path。

Layer 1：``/api/submit`` POST 存在，Flask test_client 可用。
Layer 2：空 payload POST 在 100ms 内返回。
Layer 3：1KB 文本 payload POST 在 200ms 内返回。

本地实测空 payload 约 10–30ms、1KB 约 30–60ms；预算留 3–5× 容差防
CI 抖动，真实退化（如新 sync I/O）仍会触发。
"""

from __future__ import annotations

import time
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent

PERF_BUDGETS_MS = {
    "submit_empty_payload": 100,
    "submit_1kb_payload": 200,
}


@pytest.fixture
def web_ui_app():
    """最小 WebFeedbackUI，供 test_client 使用。"""
    from ai_intervention_agent.web_ui import WebFeedbackUI

    ui = WebFeedbackUI(
        prompt="test prompt",
        predefined_options=None,
        task_id="r348-test-task",
    )
    return ui, ui.app


class TestLayer1Anchor:
    """``/api/submit`` POST 已注册且 test_client 可用。"""

    def test_app_has_submit_route(self, web_ui_app):
        _ui, app = web_ui_app
        rules = [r.rule for r in app.url_map.iter_rules()]
        assert "/api/submit" in rules, (
            f"/api/submit POST route not registered. Routes: {rules}"
        )

    def test_test_client_works(self, web_ui_app):
        _ui, app = web_ui_app
        client = app.test_client()
        assert client is not None


class TestLayer2EmptyPayloadLatency:
    """空 payload POST 中位延迟 < 100ms。"""

    def test_empty_payload_within_budget(self, web_ui_app):
        _ui, app = web_ui_app
        client = app.test_client()

        # warmup，去掉首次 import / lazy init
        for _ in range(3):
            client.post("/api/submit", json={"interactive_feedback": ""})

        elapsed_ms_list = []
        for _ in range(5):
            t0 = time.perf_counter()
            resp = client.post("/api/submit", json={"interactive_feedback": ""})
            elapsed_ms_list.append((time.perf_counter() - t0) * 1000)

        median_ms = sorted(elapsed_ms_list)[len(elapsed_ms_list) // 2]
        assert median_ms < PERF_BUDGETS_MS["submit_empty_payload"], (
            f"median /api/submit empty payload latency = "
            f"{median_ms:.2f}ms (5 runs: {elapsed_ms_list}), exceeds "
            f"budget {PERF_BUDGETS_MS['submit_empty_payload']}ms. "
            f"Investigate sync I/O or lock contention in hot path."
        )


class TestLayer3ReasonablePayloadLatency:
    """1KB 文本 payload POST 中位延迟 < 200ms。"""

    def test_1kb_payload_within_budget(self, web_ui_app):
        _ui, app = web_ui_app
        client = app.test_client()
        payload_text = "x" * 1024  # 1KB

        for _ in range(3):
            client.post("/api/submit", json={"interactive_feedback": payload_text})

        elapsed_ms_list = []
        for _ in range(5):
            t0 = time.perf_counter()
            resp = client.post(
                "/api/submit", json={"interactive_feedback": payload_text}
            )
            elapsed_ms_list.append((time.perf_counter() - t0) * 1000)

        median_ms = sorted(elapsed_ms_list)[len(elapsed_ms_list) // 2]
        assert median_ms < PERF_BUDGETS_MS["submit_1kb_payload"], (
            f"median /api/submit 1KB payload latency = "
            f"{median_ms:.2f}ms (5 runs: {elapsed_ms_list}), exceeds "
            f"budget {PERF_BUDGETS_MS['submit_1kb_payload']}ms. "
            f"Investigate markdown render / sanitize overhead."
        )
