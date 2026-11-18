"""Three texts of the Web UI say what the routes and the page really do.

* ``GET /api/config``: a task that holds no options gives ``[]`` when it came from
  ``interactive_feedback`` or from a ``POST /api/tasks`` with an empty array. It gives ``null``
  only when ``POST /api/tasks`` left the field out. No task gives ``[]``. The Swagger text said
  ``null`` for every task without options.
* ``POST /api/update-language``: ``500`` is an unexpected error while the config is updated. A
  write that fails later, in the background thread, never reaches the answer. The Swagger text
  called the ``500`` "writing the config failed".
* The page says "Could not load the question" when ``/api/config`` fails. It said "settings",
  which the page only has behind the gear button.
"""

from __future__ import annotations

import json
import re
from collections.abc import Iterator
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

import pytest
from flask.testing import FlaskClient

from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI

REPO_ROOT = Path(__file__).resolve().parent.parent
STATIC = REPO_ROOT / "src" / "ai_intervention_agent" / "static"
LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}


@pytest.fixture
def client() -> Iterator[FlaskClient]:
    with pytest.MonkeyPatch.context() as env:
        env.setenv("AI_AGENT_ENABLE_SWAGGER", "1")
        instance = WebFeedbackUI(prompt="", auto_resubmit_timeout=0, port=19871)
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    queue = get_task_queue()
    queue.clear_all_tasks()
    try:
        yield instance.app.test_client()
    finally:
        queue.clear_all_tasks()


def _config(client: FlaskClient) -> dict[str, Any]:
    response = client.get("/api/config?html=0", environ_base=LOOPBACK)
    assert response.status_code == 200
    body = response.get_json()
    assert isinstance(body, dict)
    return body


def _post_task(client: FlaskClient, task_id: str, **fields: Any) -> None:
    response = client.post(
        "/api/tasks",
        json={"task_id": task_id, "prompt": "a question", **fields},
        environ_base=LOOPBACK,
    )
    assert response.status_code == 200, response.get_data(as_text=True)


def _spec(client: FlaskClient) -> dict[str, Any]:
    response = client.get("/apispec_1.json", environ_base=LOOPBACK)
    assert response.status_code == 200
    spec = response.get_json()
    assert isinstance(spec, dict)
    return spec


class TestTheOptionsOfTheConfigRoute:
    def test_no_task_gives_an_empty_list(self, client: FlaskClient) -> None:
        config = _config(client)
        assert config["has_content"] is False
        assert config["predefined_options"] == []

    def test_a_task_posted_with_an_empty_list_gives_an_empty_list(
        self, client: FlaskClient
    ) -> None:
        _post_task(client, "with-empty-list", predefined_options=[])
        config = _config(client)
        assert config["task_id"] == "with-empty-list"
        assert config["predefined_options"] == []

    def test_a_task_posted_without_the_field_gives_null(
        self, client: FlaskClient
    ) -> None:
        _post_task(client, "without-the-field")
        config = _config(client)
        assert config["task_id"] == "without-the-field"
        assert config["predefined_options"] is None

    def test_the_mcp_server_always_sends_a_list(self) -> None:
        # ``interactive_feedback`` posts the cleaned list, which is ``[]`` without options.
        from ai_intervention_agent.server_config import clean_predefined_options

        assert clean_predefined_options(None) == ([], [])
        source = (
            REPO_ROOT / "src" / "ai_intervention_agent" / "server_feedback.py"
        ).read_text("utf-8")
        assert '"predefined_options": predefined_options_list,' in source
        assert "predefined_options_list = cleaned_options" in source

    def test_the_swagger_text_names_the_three_cases(self, client: FlaskClient) -> None:
        schema = _spec(client)["paths"]["/api/config"]["get"]["responses"]["200"][
            "schema"
        ]
        text = schema["properties"]["predefined_options"]["description"]
        assert "没有任务时为 []" in text
        assert "激活的任务没有选项时为 []" in text
        assert "只有经 ``POST /api/tasks`` 创建且没传该字段的任务才是 null" in text


class TestTheFiveHundredOfTheLanguageRoute:
    def test_an_error_while_the_config_is_updated_gives_500(
        self, client: FlaskClient
    ) -> None:
        config = MagicMock()
        config.update_section.side_effect = OSError("the section could not be updated")
        with patch("ai_intervention_agent.web_ui.get_config", return_value=config):
            response = client.post(
                "/api/update-language",
                json={"language": "en"},
                environ_base=LOOPBACK,
            )
        assert response.status_code == 500
        assert response.get_json()["status"] == "error"

    def test_the_swagger_text_does_not_call_it_a_failed_write(
        self, client: FlaskClient
    ) -> None:
        post = _spec(client)["paths"]["/api/update-language"]["post"]
        answer = post["responses"]["500"]
        assert answer["description"] == (
            "更新配置时发生未预期的错误；写盘失败不走这里（见 200 的 persisted）"
        )
        message = answer["schema"]["properties"]["message"]["description"]
        assert message == "人类可读的错误说明"
        # The same block says where a failed write shows up.
        persisted = post["responses"]["200"]["schema"]["properties"]["persisted"]
        assert "写盘失败" in persisted["description"]
        assert "后台线程" in persisted["description"]


class TestThePageSaysWhatItCouldNotLoad:
    def test_the_text_is_used_only_when_the_config_load_fails(self) -> None:
        uses = [
            path.name
            for path in sorted((STATIC / "js").glob("*.js"))
            if not path.name.endswith(".min.js")
            and "status.loadFailed" in path.read_text("utf-8")
        ]
        assert uses == ["app.js"]
        source = (STATIC / "js" / "app.js").read_text("utf-8")
        assert source.count('t("status.loadFailed")') == 1
        function = source.split("async function loadConfig() {", 1)[1]
        function = function.split("\nfunction setElementDisplayById", 1)[0]
        assert re.search(r'fetchWithTimeout\(\s*"/api/config\?html=0"', function)
        catch = function.rsplit("} catch (error) {", 1)[1]
        assert 't("status.loadFailed")' in catch

    def test_no_language_blames_the_settings(self) -> None:
        expected = {
            "en": "Could not load the question. Refresh the page.",
            "zh-CN": "没能加载提问，请刷新页面",
            "zh-TW": "沒能載入提問，請重新整理頁面",
        }
        for lang, text in expected.items():
            path = STATIC / "locales" / f"{lang}.json"
            assert json.loads(path.read_text("utf-8"))["status"]["loadFailed"] == text
        assert not re.search(
            r"settings|设置|設定",
            " ".join(expected.values()),
        )
