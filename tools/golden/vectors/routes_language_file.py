"""Record `POST /api/update-language` on a real config file, good and broken.

`tests/test_language_route_says_when_the_file_cannot_take_the_change_r1069.py` runs the route
with a real `ConfigManager` on a file that cannot be parsed. The route then keeps the language in
memory, says `"persisted": false`, and leaves the file as the person wrote it. This recorder plays
the same files and bodies through the real Flask app. The replay in
`crates/ai-intervention-agent/tests/vectors_routes_language_file.rs` runs them against the Rust
router on a manager over the same bytes.

A case is a file and a list of steps. Each step has one output, in the same order:

- `post`: sends `json` as the body, or no body and no content type when the step says `empty`.
  The output has `status`, `text`, `language` (what the manager holds in memory afterwards) and
  `warned` (whether the route logged that the change is in memory only).
- `set_language`: changes the language in memory, to show that a later request replaces it.
- `save`: asks the manager to write what waits. The output has `file_changed` (did the bytes of
  the file change) and `file_language` (the language a parser finds in the file, or null when
  the file cannot be parsed).
- `write`: replaces the file. `reload`: reads it again. The output has the language in memory.

The files are `VALID` and three broken ones: a line that is no TOML, a key twice, and bytes that
are no text. The bodies are the four languages, four values the route refuses, a body without a
language, and bodies that are no object.

Decision D1 is left out on purpose: no body holds NaN, Infinity or an integer over 64 bits.
"""

from __future__ import annotations

import base64
import sys
import tomllib
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

CONFIG_DIR = isolate_config()

from ai_intervention_agent.config_manager import ConfigManager  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402

URL = "/api/update-language"
LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
LANGUAGES = ["auto", "en", "zh-CN", "zh-TW"]
SENTINEL = "a-value-the-test-replaces"
WARNING = "界面语言只在内存里更新了"

VALID = (
    b"[web_ui]\nport = 18792\nlanguage = 'auto'\n\n[notification]\nsound_volume = 80\n"
)
BROKEN: dict[str, bytes] = {
    "line-that-is-no-toml": (
        b"[web_ui]\nport = 18792\nthis is not valid toml\n\n[notification]\nsound_volume = 80\n"
    ),
    "same-key-twice": b"[web_ui]\nport = 18792\nport = 18793\n",
    "binary-garbage": bytes(range(256)) * 4,
}
REFUSED = ["fr", "", "zh-cn", "EN", "zh_CN"]
# A body that is no object. `None` is a request with no body and no content type.
NOT_OBJECTS: list[Any] = ["a string", 12, [1, 2], None]


def b64(data: bytes) -> str:
    return base64.b64encode(data).decode()


def post(body: Any) -> dict[str, Any]:
    """A request with a JSON body, or with no body and no content type for `None`."""
    if body is None:
        return {"op": "post", "empty": True}
    return {"op": "post", "json": body}


def make_client() -> Any:
    ui = WebFeedbackUI(
        prompt="r1069", task_id="r1069-task", auto_resubmit_timeout=0, port=19969
    )
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    return ui.app.test_client()


def cases() -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []

    def add(name: str, content: bytes, *steps: dict[str, Any]) -> None:
        out.append({"name": name, "file_b64": b64(content), "steps": list(steps)})

    for kind, content in BROKEN.items():
        for language in LANGUAGES:
            add(
                f"broken {kind} {language}",
                content,
                {"op": "set_language", "value": SENTINEL},
                post({"language": language}),
                {"op": "save"},
            )
    for language in LANGUAGES:
        add(f"good {language}", VALID, post({"language": language}), {"op": "save"})
    add(
        "the file is fixed",
        BROKEN["line-that-is-no-toml"],
        post({"language": "en"}),
        {"op": "write", "b64": b64(VALID)},
        {"op": "reload"},
        post({"language": "zh-CN"}),
        {"op": "save"},
    )
    add("no language is auto", BROKEN["line-that-is-no-toml"], post({}))
    for value in REFUSED:
        add(
            f"refused {value!r}",
            BROKEN["line-that-is-no-toml"],
            post({"language": value}),
        )
    for body in NOT_OBJECTS:
        add(f"not an object {body!r}", BROKEN["line-that-is-no-toml"], post(body))
    add(
        "a refusal on a good file",
        VALID,
        post({"language": "fr"}),
        post({"language": "en"}),
        post({"language": "fr"}),
    )
    return out


class Run:
    """One case: a real manager on a real file, behind the real route."""

    def __init__(self, client: Any, index: int, content: bytes) -> None:
        self.client = client
        self.path = CONFIG_DIR / f"case-{index}.toml"
        self.path.write_bytes(content)
        self.manager = ConfigManager(str(self.path))

    def language(self) -> Any:
        return self.manager.get_section("web_ui").get("language")

    def post(self, body: Any) -> dict[str, Any]:
        kwargs: dict[str, Any] = {"environ_overrides": LOOPBACK}
        if body is not None:
            kwargs["json"] = body
        with (
            mock.patch(
                "ai_intervention_agent.web_ui.get_config", return_value=self.manager
            ),
            mock.patch("ai_intervention_agent.web_ui.logger") as log,
        ):
            resp = self.client.post(URL, **kwargs)
        warned = any(
            WARNING in str(call.args[0]) for call in log.warning.call_args_list
        )
        return {
            "status": resp.status_code,
            "text": resp.get_data(as_text=True),
            "language": self.language(),
            "warned": warned,
        }

    def file_language(self) -> Any:
        try:
            return tomllib.loads(self.path.read_text(encoding="utf-8"))["web_ui"][
                "language"
            ]
        except (UnicodeDecodeError, tomllib.TOMLDecodeError, KeyError):
            return None

    def step(self, step: dict[str, Any]) -> dict[str, Any]:
        op = step["op"]
        if op == "post":
            return self.post(step.get("json"))
        if op == "set_language":
            self.manager.update_section("web_ui", {"language": step["value"]})
            return {"language": self.language()}
        if op == "save":
            before = self.path.read_bytes()
            self.manager.force_save()
            return {
                "file_changed": self.path.read_bytes() != before,
                "file_language": self.file_language(),
            }
        if op == "write":
            self.path.write_bytes(base64.b64decode(step["b64"]))
            return {}
        if op == "reload":
            self.manager.reload()
            return {"language": self.language()}
        raise ValueError(op)


def record(client: Any) -> list[dict[str, Any]]:
    out = []
    for index, case in enumerate(cases()):
        run = Run(client, index, base64.b64decode(case["file_b64"]))
        try:
            outputs = [run.step(step) for step in case["steps"]]
        finally:
            run.manager.shutdown()
        out.append({"in": case, "out": outputs})
    return out


def main() -> None:
    write_vectors("routes_language_file", {"cases": record(make_client())})


if __name__ == "__main__":
    main()
