"""R1020: the text of an answer reaches the agent with ``\\n`` line breaks only.

A browser encodes every line break of a text field in a ``multipart/form-data`` body as CR LF (the
HTML standard says so; ``fetch`` in Node does the same), and the Web UI page and the VS Code panel
both post their answer as ``FormData``.  The text area itself holds ``\\n`` (that is what its value is
by definition), so an answer typed on two lines arrived at ``POST /api/tasks/<id>/submit`` as
``first line\\r\\nsecond line`` and was stored, and handed to the agent, exactly like that: the block
the agent reads has the server's own layout in ``\\n`` (``选择的选项:\\n- a``, the blank line between
the parts) and the user's line breaks in ``\\r\\n``.  Anything the agent does with the text next sees
stray carriage returns: they end up in files it writes, in regular expressions that look for ``\\n``,
in commit messages and diffs.

The server now turns CR LF and a lone CR into ``\\n`` where it takes the text in: one helper,
``normalize_line_breaks``, used by the route the page and the panel use and by the three ways
``POST /api/submit`` reads the text (a form with files, a form without, a JSON object, also under
its old name ``user_input``).  Nothing else about the text changes: the task route still does not
trim it, the legacy route still does, the other Unicode line separators (U+2028, U+2029, U+0085,
VT, FF) are left alone, and the pictures and the ticks are not touched.

The tests send the bytes a browser sends (CR LF in the multipart body) and read what the queue
stored, then what the agent would read, ``parse_structured_response`` of the stored answer.
"""

from __future__ import annotations

import io
import itertools
import re
from collections.abc import Iterator
from typing import Any

import pytest
from flask.testing import FlaskClient
from mcp.types import TextContent

from ai_intervention_agent import server_config
from ai_intervention_agent.task_queue_singleton import get_task_queue
from ai_intervention_agent.web_ui import WebFeedbackUI
from ai_intervention_agent.web_ui_routes import _request_body

LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
URLENCODED = "application/x-www-form-urlencoded"
MULTIPART = "multipart/form-data"
PNG = b"\x89PNG\r\n\x1a\n" + bytes(64)

_numbers = itertools.count(1)


@pytest.fixture(scope="module")
def ui() -> WebFeedbackUI:
    instance = WebFeedbackUI(
        prompt="r1020", task_id="r1020-ui", auto_resubmit_timeout=0, port=19921
    )
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    object.__setattr__(instance, "shutdown_server", lambda: None)
    return instance


@pytest.fixture
def client(ui: WebFeedbackUI) -> FlaskClient:
    return ui.app.test_client()


@pytest.fixture
def task() -> Iterator[str]:
    """A queued question to answer.  The route queue is the process-wide one."""
    shared = get_task_queue()
    task_id = f"r1020-task-{next(_numbers)}"
    assert shared.add_task(task_id=task_id, prompt="p", auto_resubmit_timeout=0)
    try:
        yield task_id
    finally:
        if shared.get_task(task_id) is not None:
            shared.remove_task(task_id)


def post(client: FlaskClient, task_id: str, **kwargs: Any) -> Any:
    return client.post(
        f"/api/tasks/{task_id}/submit",
        environ_base=LOOPBACK,
        headers={"Accept-Language": "en"},
        **kwargs,
    )


def legacy_post(client: FlaskClient, **kwargs: Any) -> Any:
    return client.post(
        "/api/submit",
        environ_base=LOOPBACK,
        headers={"Accept-Language": "en"},
        **kwargs,
    )


def stored_answer(task_id: str) -> dict[str, Any]:
    found = get_task_queue().get_task(task_id)
    assert found is not None
    assert found.result is not None, "the question was not answered"
    return found.result


def stored_text(task_id: str) -> str:
    return stored_answer(task_id)["user_input"]


def answer_via_the_task_route(client: FlaskClient, task_id: str, text: str) -> str:
    """Post ``text`` the way the page does and give back what the queue kept."""
    response = post(
        client,
        task_id,
        data={"feedback_text": text, "selected_options": "[]"},
        content_type=MULTIPART,
    )
    assert response.status_code == 200, response.get_data(as_text=True)[:200]
    return stored_text(task_id)


class TestTheRouteOfThePageStoresPlainLineBreaks:
    @pytest.mark.parametrize("content_type", [MULTIPART, URLENCODED])
    def test_the_crlf_a_browser_sends_becomes_lf(
        self, client: FlaskClient, task: str, content_type: str
    ) -> None:
        response = post(
            client,
            task,
            data={"feedback_text": "line one\r\nline two", "selected_options": "[]"},
            content_type=content_type,
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored_text(task) == "line one\nline two"

    def test_a_lone_cr_becomes_lf(self, client: FlaskClient, task: str) -> None:
        assert answer_via_the_task_route(client, task, "one\rtwo") == "one\ntwo"

    def test_all_three_kinds_in_one_text(self, client: FlaskClient, task: str) -> None:
        text = "crlf\r\nlone cr\rlf\nend"
        assert answer_via_the_task_route(client, task, text) == (
            "crlf\nlone cr\nlf\nend"
        )

    def test_blank_lines_stay_as_many_as_they_were(
        self, client: FlaskClient, task: str
    ) -> None:
        assert answer_via_the_task_route(client, task, "a\r\n\r\n\r\nb") == "a\n\n\nb"

    def test_a_cr_in_front_of_a_crlf_is_two_line_breaks(
        self, client: FlaskClient, task: str
    ) -> None:
        assert answer_via_the_task_route(client, task, "a\r\r\nb") == "a\n\nb"

    def test_a_text_of_line_breaks_only_is_kept_as_such(
        self, client: FlaskClient, task: str
    ) -> None:
        assert answer_via_the_task_route(client, task, "\r\n\r\n") == "\n\n"

    def test_the_breaks_at_the_ends_become_lf_and_are_not_trimmed(
        self, client: FlaskClient, task: str
    ) -> None:
        text = answer_via_the_task_route(client, task, "\r\n  hi  \r\n")
        assert text == "\n  hi  \n"

    def test_control_this_route_still_does_not_trim_the_text(
        self, client: FlaskClient, task: str
    ) -> None:
        text = answer_via_the_task_route(client, task, "\n  hi  \n")
        assert text == "\n  hi  \n"

    def test_control_a_text_with_no_cr_is_stored_as_it_came(
        self, client: FlaskClient, task: str
    ) -> None:
        text = "tab\there\nlf only, 😀, 中文,  two spaces  "
        assert answer_via_the_task_route(client, task, text) == text

    def test_control_the_other_line_separators_are_left_alone(
        self, client: FlaskClient, task: str
    ) -> None:
        text = "a\u2028b\u2029c\u0085d\x0be\x0cf"
        assert answer_via_the_task_route(client, task, text) == text

    def test_control_the_picture_and_the_ticks_are_not_touched(
        self, client: FlaskClient, task: str
    ) -> None:
        response = post(
            client,
            task,
            data={
                "feedback_text": "see\nthe picture",
                "selected_options": '["a", "b"]',
                "image_0": (io.BytesIO(PNG), "shot.png"),
            },
            content_type=MULTIPART,
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        answer = stored_answer(task)
        assert answer["user_input"] == "see\nthe picture"
        assert answer["selected_options"] == ["a", "b"]
        assert len(answer["images"]) == 1

    def test_the_text_is_normalized_next_to_a_picture_too(
        self, client: FlaskClient, task: str
    ) -> None:
        response = post(
            client,
            task,
            data={
                "feedback_text": "see\r\nthe picture",
                "selected_options": "[]",
                "image_0": (io.BytesIO(PNG), "shot.png"),
            },
            content_type=MULTIPART,
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored_text(task) == "see\nthe picture"


class TestTheLegacyRouteDoesTheSame:
    def test_a_form_with_a_file(self, client: FlaskClient, task: str) -> None:
        response = legacy_post(
            client,
            data={
                "task_id": task,
                "feedback_text": "  one\r\ntwo\rthree\nfour  \r\n",
                "image_0": (io.BytesIO(PNG), "shot.png"),
            },
            content_type=MULTIPART,
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored_text(task) == "one\ntwo\nthree\nfour"

    @pytest.mark.parametrize("content_type", [MULTIPART, URLENCODED])
    def test_a_form_without_a_file(
        self, client: FlaskClient, task: str, content_type: str
    ) -> None:
        response = legacy_post(
            client,
            data={"task_id": task, "feedback_text": "  one\r\ntwo\rthree\nfour  \r\n"},
            content_type=content_type,
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored_text(task) == "one\ntwo\nthree\nfour"

    def test_a_json_object(self, client: FlaskClient, task: str) -> None:
        response = legacy_post(
            client,
            json={"task_id": task, "feedback_text": "  one\r\ntwo\rthree\nfour  \r\n"},
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored_text(task) == "one\ntwo\nthree\nfour"

    def test_a_json_object_that_uses_the_old_name(
        self, client: FlaskClient, task: str
    ) -> None:
        response = legacy_post(
            client,
            json={"task_id": task, "user_input": "  one\r\ntwo\rthree\nfour  \r\n"},
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored_text(task) == "one\ntwo\nthree\nfour"

    @pytest.mark.parametrize(
        "kind", ["form with a file", "form", "json", "json, old name"]
    )
    def test_control_a_text_with_no_cr_is_stored_as_it_came_only_trimmed(
        self, client: FlaskClient, task: str, kind: str
    ) -> None:
        text = "tab\there\nlf only, 😀, 中文,  two spaces"
        if kind == "form with a file":
            kwargs: dict[str, Any] = {
                "data": {
                    "task_id": task,
                    "feedback_text": f" {text} ",
                    "image_0": (io.BytesIO(PNG), "shot.png"),
                },
                "content_type": MULTIPART,
            }
        elif kind == "form":
            kwargs = {
                "data": {"task_id": task, "feedback_text": f" {text} "},
                "content_type": URLENCODED,
            }
        elif kind == "json":
            kwargs = {"json": {"task_id": task, "feedback_text": f" {text} "}}
        else:
            kwargs = {"json": {"task_id": task, "user_input": f" {text} "}}
        response = legacy_post(client, **kwargs)
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored_text(task) == text

    def test_control_the_other_line_separators_are_left_alone(
        self, client: FlaskClient, task: str
    ) -> None:
        text = "a\u2028b\u2029c\u0085d"
        response = legacy_post(client, json={"task_id": task, "feedback_text": text})
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert stored_text(task) == text

    def test_the_answer_kept_on_the_page_object_is_the_same_text(
        self, client: FlaskClient, ui: WebFeedbackUI, task: str
    ) -> None:
        response = legacy_post(
            client, json={"task_id": task, "feedback_text": "one\r\ntwo"}
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        assert ui.feedback_result is not None
        assert ui.feedback_result["user_input"] == "one\ntwo"


class TestTheAgentReadsPlainLineBreaks:
    @pytest.fixture(autouse=True)
    def _no_prompt_suffix(self, monkeypatch: pytest.MonkeyPatch) -> None:
        # What follows the answer comes from the configuration of whoever runs the tests.
        monkeypatch.setattr(
            server_config, "_append_prompt_suffix", lambda text, **_task: text
        )

    @staticmethod
    def _block_text(answer: dict[str, Any]) -> str:
        """The text of the last block, which is the one that carries the answer."""
        last = server_config.parse_structured_response(answer)[-1]
        assert isinstance(last, TextContent)
        return last.text

    def test_the_text_block_of_a_two_line_answer_has_no_cr(
        self, client: FlaskClient, task: str
    ) -> None:
        answer_via_the_task_route(client, task, "first\r\nsecond\r\n\r\nfourth")
        text = self._block_text(stored_answer(task))
        assert text == "用户输入: first\nsecond\n\nfourth"
        assert "\r" not in text

    def test_ticks_text_and_a_picture_in_one_block_have_no_cr(
        self, client: FlaskClient, task: str
    ) -> None:
        response = post(
            client,
            task,
            data={
                "feedback_text": "first\r\nsecond",
                "selected_options": '["a", "b"]',
                "image_0": (io.BytesIO(PNG), "shot.png"),
            },
            content_type=MULTIPART,
        )
        assert response.status_code == 200, response.get_data(as_text=True)[:200]
        text = self._block_text(stored_answer(task))
        assert "选择的选项:\n- a\n- b" in text
        assert "用户输入: first\nsecond" in text
        assert "\r" not in text

    def test_control_the_layout_of_the_block_is_what_it_was(
        self, client: FlaskClient, task: str
    ) -> None:
        response = post(
            client,
            task,
            data={"feedback_text": "one line", "selected_options": '["a"]'},
            content_type=MULTIPART,
        )
        assert response.status_code == 200
        assert self._block_text(stored_answer(task)) == (
            "选择的选项:\n- a\n\n用户输入: one line"
        )


class TestTheHelper:
    @pytest.mark.parametrize(
        ("raw", "expected"),
        [
            ("", ""),
            ("no line break", "no line break"),
            ("a\nb", "a\nb"),
            ("a\r\nb", "a\nb"),
            ("a\rb", "a\nb"),
            ("a\r\n\r\nb", "a\n\nb"),
            ("a\r\rb", "a\n\nb"),
            ("a\r\r\nb", "a\n\nb"),
            ("a\n\rb", "a\n\nb"),
            ("\r", "\n"),
            ("\r\n", "\n"),
            ("\r\n\r", "\n\n"),
            ("a\u2028b\u2029c\u0085d\x0be\x0cf", "a\u2028b\u2029c\u0085d\x0be\x0cf"),
        ],
    )
    def test_the_table(self, raw: str, expected: str) -> None:
        assert _request_body.normalize_line_breaks(raw) == expected

    def test_whatever_the_mix_no_cr_is_left_and_every_break_counts_once(self) -> None:
        # Every text of up to seven characters from CR, LF, a letter and a space; the
        # reference is a regular expression, not the implementation's own two replaces.
        normalize = _request_body.normalize_line_breaks
        one_break = re.compile(r"\r\n|\r|\n")
        for length in range(8):
            for chars in itertools.product("\r\nx ", repeat=length):
                raw = "".join(chars)
                out = normalize(raw)
                assert "\r" not in out, repr(raw)
                assert out == one_break.sub("\n", raw), repr(raw)
                assert out.count("\n") == len(one_break.findall(raw)), repr(raw)
                assert out.replace("\n", "") == one_break.sub("", raw), repr(raw)
                assert normalize(out) == out, repr(raw)
