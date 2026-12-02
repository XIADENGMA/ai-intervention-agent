"""Record what the Web UI endpoints answer, for the page types in `aiia-types/src/page.rs`.

The recorder drives the Flask app of the Python baseline through its test client and keeps every
body that the page reads or sends. The Rust test parses each recorded response into the named
type, writes it back and compares the two as JSON, so a field that the type forgets shows up as
a difference. It also adds unknown keys to each body and checks that parsing still works.

Values that change from run to run are replaced with fixed ones: the temp directories, the
repository path, the address of this computer in a LAN URL, the clock readings of a task and the
seconds that a task has left. The skill folders are built in a temp home so that the list does not
depend on the files of whoever runs the recorder.
"""

from __future__ import annotations

import json
import logging
import os
import re
import sys
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import REPO, isolate_config, write_vectors

STATE = isolate_config()
HOME = STATE / "home"
PROJECT = STATE / "project"
for folder in (HOME, PROJECT):
    folder.mkdir()
os.environ["HOME"] = str(HOME)
os.chdir(PROJECT)

skill_dir = HOME / ".cursor" / "skills" / "demo-skill"
skill_dir.mkdir(parents=True)
(skill_dir / "SKILL.md").write_text(
    "---\nname: demo-skill\ndescription: A skill for the vectors\n---\n\nBody.\n",
    encoding="utf-8",
)
command_dir = HOME / ".cursor" / "commands"
command_dir.mkdir(parents=True)
(command_dir / "hello.md").write_text("Say hello to the user.\n", encoding="utf-8")

logging.disable(logging.CRITICAL)

from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402
from ai_intervention_agent.web_ui_routes import system as system_routes  # noqa: E402

PORT = 19377
LAN_IP = re.compile(r"http://(?!127\.)\d+\.\d+\.\d+\.\d+:")
FIXED_SERVER_TIME = 1796199238.5
FIXED_DEADLINE = 1796199358.5

RESPONSES: list[dict[str, Any]] = []
REQUESTS: list[dict[str, Any]] = []


def make_ui(prompt: str, options: list[str]) -> Any:
    ui = WebFeedbackUI(
        prompt=prompt, predefined_options=options, task_id="single-1", port=PORT
    )
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    ui.shutdown_server = lambda: None
    return ui


def normalise(value: Any) -> Any:
    """Replace the parts of an answer that depend on this machine or this minute."""
    if isinstance(value, str):
        for folder in sorted({str(STATE), str(STATE.resolve())}, key=len, reverse=True):
            value = value.replace(folder, "<state>")
        value = value.replace(str(REPO), "<repo>")
        return LAN_IP.sub("http://192.0.2.7:", value)
    if isinstance(value, list):
        return [normalise(item) for item in value]
    if isinstance(value, dict):
        out = {key: normalise(item) for key, item in value.items()}
        if "server_time" in out and "deadline" in out:
            out["server_time"] = FIXED_SERVER_TIME
            out["deadline"] = FIXED_DEADLINE
        timeout = out.get("auto_resubmit_timeout")
        left = out.get("remaining_time")
        if (
            isinstance(timeout, int)
            and isinstance(left, int)
            and 0 <= timeout - left <= 5
        ):
            out["remaining_time"] = timeout
        return out
    return value


def call(client: Any, method: str, path: str, **kwargs: Any) -> Any:
    return getattr(client, method.lower())(path, **kwargs)


def take(
    kind: str, label: str, client: Any, method: str, path: str, **kwargs: Any
) -> Any:
    """Make a request and keep its answer as a case of `kind`."""
    response = call(client, method, path, **kwargs)
    body = json.loads(response.get_data(as_text=True))
    RESPONSES.append(
        {
            "type": kind,
            "label": label,
            "method": method,
            "path": path,
            "status": response.status_code,
            "body": normalise(body),
        }
    )
    return response


def send(kind: str, label: str, client: Any, method: str, path: str, body: Any) -> Any:
    """Make a request with a JSON body, and keep the body as a case of the request type `kind`."""
    response = call(client, method, path, json=body)
    REQUESTS.append(
        {
            "type": kind,
            "label": label,
            "method": method,
            "path": path,
            "status": response.status_code,
            "body": body,
        }
    )
    return response


def submit_fields(text: str) -> dict[str, Any]:
    return {"feedback_text": text, "selected_options": "[]"}


def create_task(client: Any, task_id: str, **extra: Any) -> None:
    body = {
        "task_id": task_id,
        "prompt": f"# {task_id}",
        "predefined_options": ["A", "B"],
        "predefined_options_defaults": [True, False],
        "auto_resubmit_timeout": 120,
        "header_label": task_id,
        **extra,
    }
    response = client.post("/api/tasks", json=body)
    assert response.status_code in (200, 201), response.get_data(as_text=True)


def record() -> None:
    ui = make_ui("# Hello", ["Option A", "Option B"])
    client = ui.app.test_client()

    take("ConfigResponse", "single task mode", client, "GET", "/api/config")
    take(
        "SubmitResult",
        "legacy route answered",
        client,
        "POST",
        "/api/submit",
        data=submit_fields("x"),
        content_type="multipart/form-data",
    )

    empty_ui = make_ui("", [])
    empty_ui.initial_empty = True
    take(
        "ConfigResponse",
        "nothing to show",
        empty_ui.app.test_client(),
        "GET",
        "/api/config",
    )

    take(
        "NotificationConfigResponse",
        "defaults",
        client,
        "GET",
        "/api/get-notification-config",
    )
    send(
        "NotificationConfigUpdate",
        "page save, all keys",
        client,
        "POST",
        "/api/update-notification-config",
        {
            "enabled": True,
            "webEnabled": True,
            "webIcon": "default",
            "webTimeout": 7000,
            "autoRequestPermission": False,
            "soundEnabled": True,
            "soundFile": "deng",
            "soundMute": False,
            "soundVolume": 55,
            "mobileOptimized": True,
            "mobileVibrate": False,
            "macosNativeEnabled": True,
            "barkEnabled": True,
            "barkUrl": "https://bark.example.test/push",
            "barkDeviceKey": "device-key",
            "barkIcon": "https://example.test/icon.png",
            "barkAction": "url",
            "barkUrlTemplate": "{base_url}/?task_id={task_id}",
            "barkLevel": "timeSensitive",
            "barkVolume": 7,
            "barkSound": "alarm",
            "barkCall": True,
            "barkGroup": "agents",
            "barkIsArchive": "always",
            "barkTtl": 3600,
            "barkSubtitle": "sub",
            "barkImage": "https://example.test/image.png",
            "barkMarkdown": True,
            "barkRetract": True,
        },
    )
    take(
        "NotificationConfigResponse",
        "after a page save",
        client,
        "GET",
        "/api/get-notification-config",
    )
    send(
        "NotificationConfigUpdate",
        "one key",
        client,
        "POST",
        "/api/update-notification-config",
        {"soundVolume": 20},
    )
    take(
        "WriteReply",
        "notification config saved",
        client,
        "POST",
        "/api/update-notification-config",
        json={"soundVolume": 60},
    )
    take(
        "WriteReply",
        "notification config refused",
        client,
        "POST",
        "/api/update-notification-config",
        json={"barkLevel": 5},
    )

    take(
        "FeedbackPromptsResponse",
        "defaults",
        client,
        "GET",
        "/api/get-feedback-prompts",
    )
    send(
        "FeedbackConfigUpdate",
        "all keys",
        client,
        "POST",
        "/api/update-feedback-config",
        {
            "frontend_countdown": 123,
            "resubmit_prompt": "again",
            "prompt_suffix": "\nsuffix",
            "resubmit_followups": ["one", "two"],
            "resubmit_mode": "rotate",
            "prompt_suffix_presets": [
                {"phase": "plan", "label": "Plan", "suffix": "Plan first"},
                {"phase": "", "label": "Fix", "suffix": ""},
            ],
        },
    )
    take(
        "FeedbackPromptsResponse",
        "after a save",
        client,
        "GET",
        "/api/get-feedback-prompts",
    )
    send(
        "FeedbackConfigUpdate",
        "one key",
        client,
        "POST",
        "/api/update-feedback-config",
        {"frontend_countdown": 30},
    )
    take(
        "WriteReply",
        "feedback config refused",
        client,
        "POST",
        "/api/update-feedback-config",
        json={"frontend_countdown": "x"},
    )
    take(
        "WriteReply",
        "feedback config saved",
        client,
        "POST",
        "/api/update-feedback-config",
        json={"resubmit_mode": "escalate"},
    )
    take(
        "WriteReply",
        "feedback config reset",
        client,
        "POST",
        "/api/reset-feedback-config",
    )

    send(
        "LanguageUpdate",
        "language",
        client,
        "POST",
        "/api/update-language",
        {"language": "zh-TW"},
    )
    take(
        "WriteReply",
        "language saved",
        client,
        "POST",
        "/api/update-language",
        json={"language": "en"},
    )
    take(
        "WriteReply",
        "language refused",
        client,
        "POST",
        "/api/update-language",
        json={"language": "fr"},
    )

    send(
        "BarkTestRequest",
        "empty key",
        client,
        "POST",
        "/api/test-bark",
        {
            "bark_url": "https://api.day.app/push",
            "bark_device_key": "",
            "bark_icon": "",
            "bark_action": "none",
            "bark_url_template": "{base_url}/?task_id={task_id}",
            "bark_level": "default",
            "bark_volume": 5,
            "bark_sound": "",
            "bark_call": False,
            "bark_group": "",
            "bark_is_archive": "default",
            "bark_ttl": 0,
            "bark_subtitle": "",
            "bark_image": "",
            "bark_markdown": False,
        },
    )
    take(
        "WriteReply",
        "bark test refused",
        client,
        "POST",
        "/api/test-bark",
        json={"bark_device_key": ""},
    )

    take("WriteReply", "close", client, "POST", "/api/close")

    take(
        "OpenConfigFileInfo",
        "info",
        client,
        "GET",
        "/api/system/open-config-file/info",
    )
    with mock.patch.object(system_routes.subprocess, "Popen") as popen:
        popen.return_value = mock.Mock()
        take(
            "OpenConfigFileResult",
            "opened",
            client,
            "POST",
            "/api/system/open-config-file",
            json={},
        )
    take(
        "NetworkBaseUrlStatus",
        "loopback",
        client,
        "GET",
        "/api/system/network-base-url-status",
    )
    take(
        "SuccessReply",
        "ios banner dismissed",
        client,
        "POST",
        "/api/system/ios-a2hs-dismiss",
    )
    take("SkillsResponse", "demo skills", client, "GET", "/api/skills")

    create_task(client, "t1", loop_id="loop-1", iteration_label="Round 1")
    create_task(client, "t2")
    take("ConfigResponse", "active task", client, "GET", "/api/config")
    take(
        "ActivateResult",
        "activated",
        client,
        "POST",
        "/api/tasks/t2/activate",
    )
    take(
        "ActivateResult",
        "activate refused",
        client,
        "POST",
        "/api/tasks/nope/activate",
    )
    take(
        "SubmitResult",
        "task answered",
        client,
        "POST",
        "/api/tasks/t1/submit",
        data=submit_fields("done"),
        content_type="multipart/form-data",
    )
    take(
        "SubmitResult",
        "task answered twice",
        client,
        "POST",
        "/api/tasks/t1/submit",
        data=submit_fields("again"),
        content_type="multipart/form-data",
    )
    take(
        "SubmitResult",
        "task unknown",
        client,
        "POST",
        "/api/tasks/nope/submit",
        data=submit_fields("x"),
        content_type="multipart/form-data",
    )
    take("ConfigResponse", "second task active", client, "GET", "/api/config")
    take(
        "SubmitResult",
        "legacy route refused",
        client,
        "POST",
        "/api/submit",
        data={},
        content_type="multipart/form-data",
    )
    client.post("/api/tasks/t2/submit", data=submit_fields("done"))
    take("ConfigResponse", "all tasks done", client, "GET", "/api/config")


def main() -> None:
    record()
    write_vectors(
        "ui_page_types",
        {
            "about": "Answers of the Web UI endpoints and the bodies that the page sends, "
            "for aiia-types page.rs.",
            "responses": RESPONSES,
            "requests": REQUESTS,
        },
    )


if __name__ == "__main__":
    main()
