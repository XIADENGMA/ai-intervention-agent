r"""R1100: the settings page of the Web UI edits the sentences of the loop (R1099).

R1099 let the loop say different sentences: ``feedback.resubmit_followups`` (what the AI reads in round 2, 3, ...
when nobody answers), ``feedback.resubmit_mode`` (what the rounds after the last sentence say) and
``feedback.prompt_suffix_presets`` (a suffix that depends on the loop phase and the tab name of the task).
The configuration file took them, the REST routes did not know them, and the settings page had no box for
them.  Now ``GET /api/get-feedback-prompts``, ``POST /api/update-feedback-config`` and
``POST /api/reset-feedback-config`` carry them, and the settings page has two folds in its feedback group:
"Follow-up sentences" (a mode select and a list of sentences) and "Suffix by kind of task" (a list of lines
of three boxes).  A row can be moved up, moved down and removed; the list saves itself, like the boxes
around it.

What this module runs and reads:

* the Flask routes, against a configuration manager that records what is persisted, and against a real
  ``ConfigManager`` on a copy of ``config.toml.default`` (the engine writes a list of tables as ``[[...]]``
  blocks, and a list that is emptied must take them away again);
* the real ``settings-manager.js`` in Node, with a stand-in for the elements of the page that can hold
  children, attributes and listeners, driven through "loaded", "typed", "moved", "removed", "added", "saved",
  "reset" and "switched to another language";
* the real ``web_ui.html``, ``main.css`` and the three locales, read as the browser would;
* the Python readers of ``prompt_switching.py``, which the page has to agree with.

What it pins:

* (A) The routes.  ``prompt_switching.unusable_fields`` says which of the three values a caller sent cannot be
  read (a list of the wrong kind, a mode nobody knows, a table with a number where text belongs); the route
  answers ``400 invalid_value`` with the names and persists nothing, not even the valid fields of the same
  request.  What passes is stored as the readers of the configuration file read it (blank sentences go,
  conditions lose their outer white space, the limits cut), ``null`` clears, and the three keys alone count
  as a change.  The answer of the GET route and the ``defaults`` of the reset route carry the three keys.
  A real round trip through the engine keeps the file valid TOML, deletes what was deleted and keeps the
  comments and the other keys.
* (B) The readers.  A value reaches the page from a box, from ``/api/get-feedback-prompts`` and from the copy
  kept in the page; each is read by the same function, and the function does what ``prompt_switching.py``
  does, sample by sample and for every code point of the basic plane (the white space is that of Python's
  ``strip()``, which JavaScript's ``\s`` is not).  A limit counts code points, not UTF-16 units.  What the
  page reads is always something the server accepts, so one box can never make the server refuse a save.
* (C) The page.  Loading reads the three keys (and falls back to the defaults when the server is old, slow or
  wrong); the rows are drawn from the loaded values with their titles, labels, limits and the state of
  every button; a typed value is read the way the server will keep it and saved; a row moves, goes away and
  is added with the focus where a keyboard user expects it, and an empty row, which the server would not
  keep, saves nothing; the mode select saves a mode and only a mode; a reset empties both lists; switching
  the language writes the texts of the rows again without rebuilding them.
* (D) The markup, the style, the texts.  Two closed ``<details>`` in the feedback group, each with a list that
  is described by its note, an add button, a status that counts, and a badge that is hidden until there is
  a row; the locale keys exist in the three locales with the same placeholders, and the fallback text of the
  page reads like the English locale; the style has the touch size, the markers taken off, a light theme, a
  one-column layout on a phone and the rules that the global ``.btn`` would otherwise win; the
  configuration pages name the folds the way the page does.

Pattern: A (page vs. readers) + B (behaviour of the real script).
"""

from __future__ import annotations

import json
import re
import tomllib
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

import pytest
from flask.testing import FlaskClient

from ai_intervention_agent import prompt_switching, task_constants
from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.web_ui import WebFeedbackUI
from tests.test_bark_options_page_r1097 import Page
from tests.test_settings_manager_backend_sync_queue_r452 import (
    _node_available,
    _run_node,
    _settings_manager_harness,
)

REPO_ROOT = Path(__file__).resolve().parents[1]
PACKAGE = REPO_ROOT / "src" / "ai_intervention_agent"
TEMPLATE = PACKAGE / "templates" / "web_ui.html"
SETTINGS_JS = PACKAGE / "static" / "js" / "settings-manager.js"
MAIN_CSS = PACKAGE / "static" / "css" / "main.css"
LOCALES = PACKAGE / "static" / "locales"
CONFIG_TEMPLATE = REPO_ROOT / "config.toml.default"
CONFIGURATION_DOCS = (
    REPO_ROOT / "docs" / "configuration.md",
    REPO_ROOT / "docs" / "configuration.zh-CN.md",
)
NOTIFICATION = "ai_intervention_agent.web_ui_routes.notification"
LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}

needs_node = pytest.mark.skipif(
    not _node_available(), reason="node runtime unavailable"
)

THREE_KEYS = ("resubmit_followups", "resubmit_mode", "prompt_suffix_presets")
LOCALES_LIST = ["en", "zh-CN", "zh-TW"]


# --------------------------------------------------------------------------------------------------
# (A) The routes
# --------------------------------------------------------------------------------------------------

# What the three readers take: (name, value).
READABLE: list[tuple[str, Any]] = [
    ("resubmit_followups", []),
    ("resubmit_followups", ["a"]),
    ("resubmit_followups", ["a", "b", "c"]),
    ("resubmit_followups", [""]),
    ("resubmit_followups", ["   ", "\n"]),
    ("resubmit_followups", ["x"] * 30),
    ("resubmit_mode", "escalate"),
    ("resubmit_mode", "rotate"),
    ("resubmit_mode", " ROTATE "),
    ("resubmit_mode", "Escalate\n"),
    ("resubmit_mode", ""),
    ("resubmit_mode", "   "),
    ("prompt_suffix_presets", []),
    ("prompt_suffix_presets", [{}]),
    ("prompt_suffix_presets", [{"phase": "review"}]),
    ("prompt_suffix_presets", [{"phase": None, "label": None, "suffix": None}]),
    ("prompt_suffix_presets", [{"phase": "a", "label": "b", "suffix": "c"}]),
    ("prompt_suffix_presets", [{"phase": "a", "something_else": 5}]),
    ("prompt_suffix_presets", [{"suffix": "x"}] * 30),
]

# What they refuse: (name, value).
UNREADABLE: list[tuple[str, Any]] = [
    ("resubmit_followups", "a sentence"),
    ("resubmit_followups", 5),
    ("resubmit_followups", True),
    ("resubmit_followups", False),
    ("resubmit_followups", 1.5),
    ("resubmit_followups", {"a": "b"}),
    ("resubmit_followups", [1]),
    ("resubmit_followups", ["a", 1]),
    ("resubmit_followups", ["a", None]),
    ("resubmit_followups", [["a"]]),
    ("resubmit_followups", [{"a": "b"}]),
    ("resubmit_followups", [True]),
    ("resubmit_mode", 5),
    ("resubmit_mode", True),
    ("resubmit_mode", False),
    ("resubmit_mode", []),
    ("resubmit_mode", ["rotate"]),
    ("resubmit_mode", {"mode": "rotate"}),
    ("resubmit_mode", "rotat"),
    ("resubmit_mode", "rotate!"),
    ("resubmit_mode", "escalate rotate"),
    ("resubmit_mode", "\ufeffrotate"),
    ("prompt_suffix_presets", "a"),
    ("prompt_suffix_presets", 5),
    ("prompt_suffix_presets", True),
    ("prompt_suffix_presets", {"phase": "a"}),
    ("prompt_suffix_presets", [1]),
    ("prompt_suffix_presets", ["a"]),
    ("prompt_suffix_presets", [None]),
    ("prompt_suffix_presets", [[{"phase": "a"}]]),
    ("prompt_suffix_presets", [{"phase": 5}]),
    ("prompt_suffix_presets", [{"label": True}]),
    ("prompt_suffix_presets", [{"suffix": ["x"]}]),
    ("prompt_suffix_presets", [{"suffix": {"a": "b"}}]),
    ("prompt_suffix_presets", [{"phase": "a"}, 5]),
]


class TestUnusableFields:
    @pytest.mark.parametrize(("name", "value"), READABLE)
    def test_what_the_readers_can_take_is_not_refused(
        self, name: str, value: Any
    ) -> None:
        assert prompt_switching.unusable_fields({name: value}) == []

    @pytest.mark.parametrize(("name", "value"), UNREADABLE)
    def test_what_they_cannot_read_is_named(self, name: str, value: Any) -> None:
        assert prompt_switching.unusable_fields({name: value}) == [name]

    @pytest.mark.parametrize("name", THREE_KEYS)
    def test_none_is_not_given(self, name: str) -> None:
        assert prompt_switching.unusable_fields({name: None}) == []

    def test_a_name_that_is_not_one_of_the_three_is_not_judged(self) -> None:
        assert (
            prompt_switching.unusable_fields({"resubmit_prompt": 5, "other": [1]}) == []
        )

    def test_nothing_given_is_nothing_refused(self) -> None:
        assert prompt_switching.unusable_fields({}) == []

    def test_every_bad_field_is_named_once_in_the_order_of_the_table(self) -> None:
        bad = {
            "prompt_suffix_presets": [1],
            "resubmit_mode": "x",
            "resubmit_followups": "a",
        }
        assert prompt_switching.unusable_fields(bad) == list(THREE_KEYS)

    def test_a_bad_field_does_not_hide_a_good_one(self) -> None:
        mixed = {"resubmit_followups": ["a"], "resubmit_mode": 5}
        assert prompt_switching.unusable_fields(mixed) == ["resubmit_mode"]

    @pytest.mark.parametrize(("name", "value"), READABLE)
    def test_what_passes_the_check_is_read_without_trouble_by_the_normalizer(
        self, name: str, value: Any
    ) -> None:
        normalize = {
            "resubmit_followups": prompt_switching.normalize_resubmit_followups,
            "resubmit_mode": prompt_switching.normalize_resubmit_mode,
            "prompt_suffix_presets": prompt_switching.normalize_suffix_presets,
        }[name]
        once = normalize(value)
        assert normalize(once) == once


@pytest.fixture(scope="module")
def ui() -> WebFeedbackUI:
    instance = WebFeedbackUI(
        prompt="r1100", task_id="r1100-ui", auto_resubmit_timeout=0, port=19918
    )
    instance.app.config["TESTING"] = True
    instance.limiter.enabled = False
    object.__setattr__(instance, "shutdown_server", lambda: None)
    return instance


@pytest.fixture
def client(ui: WebFeedbackUI) -> FlaskClient:
    return ui.app.test_client()


@contextmanager
def recording_config(section: dict[str, Any] | None = None) -> Iterator[MagicMock]:
    """The routes run against a configuration manager that records what is persisted."""
    with patch(f"{NOTIFICATION}.get_config") as get_config:
        manager = get_config.return_value
        manager.get_section.return_value = dict(section or {})
        yield manager


def post(client: FlaskClient, body: Any) -> Any:
    return client.post("/api/update-feedback-config", json=body, environ_base=LOOPBACK)


def stored(manager: MagicMock) -> dict[str, Any]:
    """The ``feedback`` section the route handed to ``update_section``."""
    manager.update_section.assert_called_once()
    name, section = manager.update_section.call_args.args
    assert name == "feedback"
    assert isinstance(section, dict)
    return section


SECTION = {
    "frontend_countdown": 240,
    "resubmit_prompt": "FIRST",
    "prompt_suffix": "SUFFIX",
}
PRESET = {"phase": "review", "label": "Auth", "suffix": "\nCheck the diff"}


class TestGetFeedbackPrompts:
    def _get(self, client: FlaskClient, section: dict[str, Any]) -> dict[str, Any]:
        with recording_config(section):
            response = client.get("/api/get-feedback-prompts", environ_base=LOOPBACK)
        assert response.status_code == 200
        body = response.get_json()
        assert body["status"] == "success"
        config: dict[str, Any] = body["config"]
        return config

    def test_the_three_settings_are_in_the_answer(self, client: FlaskClient) -> None:
        config = self._get(
            client,
            {
                **SECTION,
                "resubmit_followups": ["F2", "F3"],
                "resubmit_mode": "rotate",
                "prompt_suffix_presets": [PRESET],
            },
        )
        assert config["resubmit_followups"] == ["F2", "F3"]
        assert config["resubmit_mode"] == "rotate"
        assert config["prompt_suffix_presets"] == [PRESET]
        assert config["resubmit_prompt"] == "FIRST"
        assert config["prompt_suffix"] == "SUFFIX"

    def test_a_section_from_before_has_the_defaults(self, client: FlaskClient) -> None:
        config = self._get(client, dict(SECTION))
        assert config["resubmit_followups"] == []
        assert config["resubmit_mode"] == "escalate"
        assert config["prompt_suffix_presets"] == []

    def test_what_the_file_holds_is_read_the_way_the_loop_reads_it(
        self, client: FlaskClient
    ) -> None:
        config = self._get(
            client,
            {
                **SECTION,
                "resubmit_followups": ["a", "  ", 5, None, "b"],
                "resubmit_mode": " ROTATE ",
                "prompt_suffix_presets": [
                    {"phase": " p ", "label": "", "suffix": "s"},
                    {},
                    3,
                    {"phase": 4},
                ],
            },
        )
        assert config["resubmit_followups"] == ["a", "b"]
        assert config["resubmit_mode"] == "rotate"
        assert config["prompt_suffix_presets"] == [
            {"phase": "p", "label": "", "suffix": "s"}
        ]

    @pytest.mark.parametrize("junk", [5, True, "text", {"a": 1}, [1, [2]]], ids=repr)
    def test_values_of_a_wrong_kind_are_the_defaults_not_an_error(
        self, client: FlaskClient, junk: Any
    ) -> None:
        config = self._get(
            client,
            {
                **SECTION,
                "resubmit_followups": junk,
                "resubmit_mode": junk,
                "prompt_suffix_presets": junk,
            },
        )
        assert config["resubmit_mode"] == "escalate"
        assert isinstance(config["resubmit_followups"], list)
        assert isinstance(config["prompt_suffix_presets"], list)

    def test_a_single_table_is_a_list_of_one(self, client: FlaskClient) -> None:
        config = self._get(client, {**SECTION, "prompt_suffix_presets": PRESET})
        assert config["prompt_suffix_presets"] == [PRESET]


class TestUpdateFeedbackConfig:
    def test_the_three_values_are_stored_the_way_the_file_reads_them(
        self, client: FlaskClient
    ) -> None:
        with recording_config(dict(SECTION)) as manager:
            response = post(
                client,
                {
                    "resubmit_followups": ["F2", "   ", "\nF3"],
                    "resubmit_mode": " Rotate ",
                    "prompt_suffix_presets": [
                        {"phase": " review ", "label": " Auth ", "suffix": "\nS "},
                        {"phase": "", "label": "", "suffix": ""},
                    ],
                },
            )
            section = stored(manager)
        assert response.status_code == 200
        assert response.get_json()["status"] == "success"
        assert "persisted" not in response.get_json()
        assert section["resubmit_followups"] == ["F2", "\nF3"]
        assert section["resubmit_mode"] == "rotate"
        assert section["prompt_suffix_presets"] == [
            {"phase": "review", "label": "Auth", "suffix": "\nS "}
        ]

    def test_what_was_not_sent_is_left_as_it_was(self, client: FlaskClient) -> None:
        before = {
            **SECTION,
            "resubmit_followups": ["old"],
            "resubmit_mode": "rotate",
            "prompt_suffix_presets": [PRESET],
        }
        with recording_config(before) as manager:
            response = post(client, {"resubmit_mode": "escalate"})
            section = stored(manager)
        assert response.status_code == 200
        assert section["resubmit_mode"] == "escalate"
        assert section["resubmit_followups"] == ["old"]
        assert section["prompt_suffix_presets"] == [PRESET]
        assert section["resubmit_prompt"] == "FIRST"

    @pytest.mark.parametrize("key", THREE_KEYS)
    def test_each_of_the_three_alone_is_a_change(
        self, client: FlaskClient, key: str
    ) -> None:
        value: Any = {
            "resubmit_followups": ["a"],
            "resubmit_mode": "rotate",
            "prompt_suffix_presets": [PRESET],
        }[key]
        with recording_config(dict(SECTION)) as manager:
            response = post(client, {key: value})
            section = stored(manager)
        assert response.status_code == 200
        assert section[key] == value

    def test_null_clears_each_of_them(self, client: FlaskClient) -> None:
        before = {
            **SECTION,
            "resubmit_followups": ["old"],
            "resubmit_mode": "rotate",
            "prompt_suffix_presets": [PRESET],
        }
        with recording_config(before) as manager:
            response = post(
                client,
                {
                    "resubmit_followups": None,
                    "resubmit_mode": None,
                    "prompt_suffix_presets": None,
                },
            )
            section = stored(manager)
        assert response.status_code == 200
        assert section["resubmit_followups"] == []
        assert section["resubmit_mode"] == "escalate"
        assert section["prompt_suffix_presets"] == []

    def test_an_empty_list_clears_it(self, client: FlaskClient) -> None:
        before = {
            **SECTION,
            "resubmit_followups": ["old"],
            "prompt_suffix_presets": [PRESET],
        }
        with recording_config(before) as manager:
            post(client, {"resubmit_followups": [], "prompt_suffix_presets": []})
            section = stored(manager)
        assert section["resubmit_followups"] == []
        assert section["prompt_suffix_presets"] == []

    def test_the_limits_cut_what_is_too_long(self, client: FlaskClient) -> None:
        with recording_config(dict(SECTION)) as manager:
            post(
                client,
                {
                    "resubmit_followups": [
                        f"s{n}"
                        for n in range(prompt_switching.RESUBMIT_FOLLOWUPS_MAX + 5)
                    ],
                    "prompt_suffix_presets": [
                        {
                            "phase": "p" * 50,
                            "label": "l" * 50,
                            "suffix": "x"
                            * (prompt_switching.PROMPT_TEXT_MAX_LENGTH + 5),
                        }
                    ]
                    * (prompt_switching.SUFFIX_PRESETS_MAX + 5),
                },
            )
            section = stored(manager)
        assert (
            len(section["resubmit_followups"])
            == prompt_switching.RESUBMIT_FOLLOWUPS_MAX
        )
        presets = section["prompt_suffix_presets"]
        assert len(presets) == prompt_switching.SUFFIX_PRESETS_MAX
        assert presets[0]["phase"] == "p" * task_constants.LOOP_LABEL_MAX_LENGTH
        assert presets[0]["label"] == "l" * task_constants.HEADER_LABEL_MAX_LENGTH
        assert len(presets[0]["suffix"]) == prompt_switching.PROMPT_TEXT_MAX_LENGTH

    @pytest.mark.parametrize(("name", "value"), UNREADABLE)
    def test_a_value_that_cannot_be_read_is_a_400_and_persists_nothing(
        self, client: FlaskClient, name: str, value: Any
    ) -> None:
        with recording_config(dict(SECTION)) as manager:
            response = post(client, {name: value, "prompt_suffix": "valid companion"})
            manager.update_section.assert_not_called()
        assert response.status_code == 400
        body = response.get_json()
        assert body["status"] == "error"
        assert body["error"] == "invalid_value"
        assert body["fields"] == [name]

    def test_every_bad_field_is_named_with_the_older_ones(
        self, client: FlaskClient
    ) -> None:
        with recording_config(dict(SECTION)) as manager:
            response = post(
                client,
                {
                    "frontend_countdown": "soon",
                    "resubmit_prompt": 5,
                    "resubmit_followups": "a",
                    "resubmit_mode": "x",
                    "prompt_suffix_presets": [1],
                },
            )
            manager.update_section.assert_not_called()
        assert response.status_code == 400
        assert sorted(response.get_json()["fields"]) == sorted(
            [
                "frontend_countdown",
                "resubmit_prompt",
                "resubmit_followups",
                "resubmit_mode",
                "prompt_suffix_presets",
            ]
        )

    @pytest.mark.parametrize("key", THREE_KEYS)
    @pytest.mark.parametrize(
        "value",
        [5, 1.5, True, False, "x", ["x", 1], {"x": 1}, [[]], [{"phase": 1}]],
        ids=repr,
    )
    def test_no_value_of_any_json_type_makes_it_a_500(
        self, client: FlaskClient, key: str, value: Any
    ) -> None:
        with recording_config(dict(SECTION)):
            response = post(client, {key: value})
        assert response.status_code in (200, 400), response.get_data(as_text=True)

    def test_the_older_fields_still_work_next_to_the_new_ones(
        self, client: FlaskClient
    ) -> None:
        with recording_config(dict(SECTION)) as manager:
            response = post(
                client,
                {
                    "frontend_countdown": 30,
                    "resubmit_prompt": "NEW",
                    "resubmit_followups": ["a"],
                },
            )
            section = stored(manager)
        assert response.status_code == 200
        assert section["frontend_countdown"] == 30
        assert section["resubmit_prompt"] == "NEW"
        assert section["resubmit_followups"] == ["a"]

    def test_a_body_with_no_known_field_changes_nothing(
        self, client: FlaskClient
    ) -> None:
        with recording_config(dict(SECTION)) as manager:
            response = post(client, {"nothing": 1})
            manager.update_section.assert_not_called()
        assert response.status_code == 200


class TestResetFeedbackConfig:
    def test_the_defaults_in_the_answer_and_in_the_file_include_the_three(
        self, client: FlaskClient
    ) -> None:
        before = {
            **SECTION,
            "resubmit_followups": ["old"],
            "resubmit_mode": "rotate",
            "prompt_suffix_presets": [PRESET],
        }
        with recording_config(before) as manager:
            response = client.post("/api/reset-feedback-config", environ_base=LOOPBACK)
            section = stored(manager)
        assert response.status_code == 200
        defaults = response.get_json()["defaults"]
        for name, expected in (
            ("resubmit_followups", []),
            ("resubmit_mode", "escalate"),
            ("prompt_suffix_presets", []),
        ):
            assert defaults[name] == expected, name
            assert section[name] == expected, name


def _real_manager(tmp_path: Path) -> tuple[ConfigManager, Path]:
    path = tmp_path / "config.toml"
    path.write_bytes(CONFIG_TEMPLATE.read_bytes())
    return ConfigManager(str(path)), path


class TestARealRoundTrip:
    LINES = [
        {"phase": "review", "label": "", "suffix": "\nCheck the diff"},
        {"phase": "", "label": "Auth", "suffix": ""},
    ]

    def test_a_save_through_the_route_is_valid_toml_and_comes_back(
        self, client: FlaskClient, tmp_path: Path
    ) -> None:
        manager, path = _real_manager(tmp_path)
        try:
            with patch(f"{NOTIFICATION}.get_config", return_value=manager):
                response = post(
                    client,
                    {
                        "resubmit_followups": ["F2", "F3"],
                        "resubmit_mode": "rotate",
                        "prompt_suffix_presets": self.LINES,
                    },
                )
                manager.force_save()
                answer = client.get("/api/get-feedback-prompts", environ_base=LOOPBACK)
        finally:
            manager.shutdown()
        assert response.status_code == 200
        text = path.read_text(encoding="utf-8")
        on_disk = tomllib.loads(text)["feedback"]
        assert on_disk["resubmit_followups"] == ["F2", "F3"]
        assert on_disk["resubmit_mode"] == "rotate"
        assert on_disk["prompt_suffix_presets"] == self.LINES
        assert text.count("[[feedback.prompt_suffix_presets]]") == 2
        config = answer.get_json()["config"]
        assert config["resubmit_followups"] == ["F2", "F3"]
        assert config["resubmit_mode"] == "rotate"
        assert config["prompt_suffix_presets"] == self.LINES

    def test_emptying_the_lists_takes_the_tables_away_again(
        self, client: FlaskClient, tmp_path: Path
    ) -> None:
        manager, path = _real_manager(tmp_path)
        try:
            with patch(f"{NOTIFICATION}.get_config", return_value=manager):
                post(client, {"prompt_suffix_presets": self.LINES})
                manager.force_save()
                response = post(
                    client,
                    {"prompt_suffix_presets": [], "resubmit_followups": []},
                )
                manager.force_save()
        finally:
            manager.shutdown()
        assert response.status_code == 200
        text = path.read_text(encoding="utf-8")
        assert "[[feedback.prompt_suffix_presets]]" not in text
        on_disk = tomllib.loads(text)["feedback"]
        assert on_disk["prompt_suffix_presets"] == []
        assert on_disk["resubmit_followups"] == []

    def test_a_line_removed_in_the_page_is_gone_for_good(
        self, client: FlaskClient, tmp_path: Path
    ) -> None:
        manager, path = _real_manager(tmp_path)
        try:
            with patch(f"{NOTIFICATION}.get_config", return_value=manager):
                post(client, {"prompt_suffix_presets": self.LINES})
                manager.force_save()
                post(client, {"prompt_suffix_presets": self.LINES[1:]})
                manager.force_save()
        finally:
            manager.shutdown()
        on_disk = tomllib.loads(path.read_text(encoding="utf-8"))["feedback"]
        assert on_disk["prompt_suffix_presets"] == self.LINES[1:]

    def test_the_reset_route_empties_what_the_page_saved(
        self, client: FlaskClient, tmp_path: Path
    ) -> None:
        manager, path = _real_manager(tmp_path)
        try:
            with patch(f"{NOTIFICATION}.get_config", return_value=manager):
                post(
                    client,
                    {
                        "resubmit_followups": ["F2"],
                        "resubmit_mode": "rotate",
                        "prompt_suffix_presets": self.LINES,
                    },
                )
                manager.force_save()
                response = client.post(
                    "/api/reset-feedback-config", environ_base=LOOPBACK
                )
                manager.force_save()
        finally:
            manager.shutdown()
        assert response.status_code == 200
        text = path.read_text(encoding="utf-8")
        assert "[[feedback.prompt_suffix_presets]]" not in text
        on_disk = tomllib.loads(text)["feedback"]
        assert on_disk["resubmit_followups"] == []
        assert on_disk["resubmit_mode"] == "escalate"
        assert on_disk["prompt_suffix_presets"] == []

    def test_the_other_keys_and_the_comments_stay(
        self, client: FlaskClient, tmp_path: Path
    ) -> None:
        manager, path = _real_manager(tmp_path)
        try:
            with patch(f"{NOTIFICATION}.get_config", return_value=manager):
                post(client, {"resubmit_followups": ["F2"]})
                manager.force_save()
        finally:
            manager.shutdown()
        text = path.read_text(encoding="utf-8")
        on_disk = tomllib.loads(text)["feedback"]
        assert on_disk["backend_max_wait"] == 600
        assert on_disk["skill_dirs"] == ["auto"]
        assert "# 重调提示语的后续句子" in text


# --------------------------------------------------------------------------------------------------
# Running the real script
# --------------------------------------------------------------------------------------------------

PRELUDE = r"""
// A stand-in for an element of the page: children, attributes, listeners, focus.
let focusedNode = null;
class FakeNode {
  constructor(tag, namespace) {
    this.tagName = String(tag).toUpperCase();
    this.namespace = namespace || null;
    this.attributes = {};
    this.children = [];
    this.parentNode = null;
    this.listeners = {};
    this.className = '';
    this.value = '';
    this.textContent = '';
    this.hidden = false;
    this.disabled = false;
  }
  get firstChild() { return this.children[0] || null; }
  get nextSibling() {
    if (!this.parentNode) return null;
    const siblings = this.parentNode.children;
    return siblings[siblings.indexOf(this) + 1] || null;
  }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  getAttribute(name) {
    return Object.prototype.hasOwnProperty.call(this.attributes, name) ? this.attributes[name] : null;
  }
  appendChild(child) {
    if (child.parentNode) child.parentNode.removeChild(child);
    child.parentNode = this;
    this.children.push(child);
    return child;
  }
  removeChild(child) {
    const index = this.children.indexOf(child);
    if (index < 0) throw new Error('removeChild: not a child');
    this.children.splice(index, 1);
    child.parentNode = null;
    return child;
  }
  insertBefore(child, reference) {
    if (child.parentNode) child.parentNode.removeChild(child);
    child.parentNode = this;
    const index = reference === null ? this.children.length : this.children.indexOf(reference);
    if (index < 0) throw new Error('insertBefore: reference is not a child');
    this.children.splice(index, 0, child);
    return child;
  }
  addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); }
  dispatch(type) { for (const fn of this.listeners[type] || []) fn({ type, target: this }); }
  focus() { focusedNode = this; }
}

const ELEMENT_IDS = {
  'resubmit-followups-list': 'ol',
  'resubmit-followups-empty': 'p',
  'resubmit-followups-add': 'button',
  'resubmit-followups-count': 'span',
  'resubmit-followups-badge': 'span',
  'suffix-presets-list': 'ol',
  'suffix-presets-empty': 'p',
  'suffix-presets-add': 'button',
  'suffix-presets-count': 'span',
  'suffix-presets-badge': 'span',
  'feedback-resubmit-mode': 'select',
  'feedback-countdown': 'input',
  'feedback-resubmit-prompt': 'textarea',
  'feedback-prompt-suffix': 'textarea',
};
const elements = {};
for (const [id, tag] of Object.entries(ELEMENT_IDS)) {
  elements[id] = new FakeNode(tag);
  elements[id].id = id;
}
elements['feedback-resubmit-mode'].value = 'escalate';
elements['resubmit-followups-badge'].hidden = true;
elements['suffix-presets-badge'].hidden = true;
sandbox.document.getElementById = (id) => (
  Object.prototype.hasOwnProperty.call(elements, id) ? elements[id] : null
);
sandbox.document.createElement = (tag) => new FakeNode(tag);
sandbox.document.createElementNS = (namespace, tag) => new FakeNode(tag, namespace);
sandbox.document.addEventListener = () => {};

// The text of a key: the key and its parameters, so that a test can tell what was asked for.
let language = '';
sandbox.t = (key, params) => language + key + (params
  ? '|' + Object.keys(params).map((name) => name + '=' + params[name]).join(',')
  : '');
const statuses = [];
sandbox.showStatus = (message, type) => { statuses.push([message, type]); };
sandbox.confirm = () => true;

const LIST_IDS = { followups: 'resubmit-followups-list', presets: 'suffix-presets-list' };
const ADD_IDS = { followups: 'resubmit-followups-add', presets: 'suffix-presets-add' };
const listOf = (kind) => elements[LIST_IDS[kind]];
const rowsOf = (kind) => listOf(kind).children;
const titleOf = (row) => row.children[0].children[0];
const buttonsOf = (row) => row.children[0].children[1].children;
const boxesOf = (row) => {
  const body = row.children[1];
  if (body.children[0].tagName === 'TEXTAREA') return { text: body.children[0] };
  return {
    phase: body.children[0].children[0].children[1],
    label: body.children[0].children[1].children[1],
    suffix: body.children[1].children[1],
  };
};
const addButton = (kind) => elements[ADD_IDS[kind]];
const type = (box, value) => { box.value = value; box.dispatch('input'); };
const leave = (box, value) => { box.value = value; box.dispatch('change'); };
const valuesOf = (kind) => Array.from(rowsOf(kind)).map((row) => {
  const boxes = boxesOf(row);
  return kind === 'followups'
    ? boxes.text.value
    : { phase: boxes.phase.value, label: boxes.label.value, suffix: boxes.suffix.value };
});
const pending = (manager) => manager._pendingDebouncedFeedbackConfigUpdates;
const flushSave = async (manager) => {
  const timer = manager._feedbackConfigDebounceTimer;
  if (!timer) return null;
  timer.fn();
  await sandbox.__flushMicrotasks(4);
  return sandbox.__fetchCalls[sandbox.__fetchCalls.length - 1];
};
const newManager = (config) => {
  const manager = new exported.SettingsManager();
  manager.settings = { ...manager.defaultSettings };
  manager.feedbackConfig = config || {};
  manager.initEventListeners();
  manager.updateFeedbackUI();
  return manager;
};
const follow = (...sentences) => ({ resubmit_followups: sentences });
const line = (phase, label, suffix) => ({ phase, label, suffix });
const out = (value) => { console.log('RESULT ' + JSON.stringify(value)); };
// A long text arrives as a recipe: {"$repeat": [character, count]} or {"$concat": [recipe, ...]}.
const resolve = (value) => {
  if (Array.isArray(value)) return value.map(resolve);
  if (value && typeof value === 'object') {
    if ('$repeat' in value) return value.$repeat[0].repeat(value.$repeat[1]);
    if ('$concat' in value) return value.$concat.map(resolve).join('');
    return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, resolve(item)]));
  }
  return value;
};
"""


def run_page(case_js: str, *values: Any) -> Any:
    """Run ``case_js`` against the real ``settings-manager.js``; the case calls ``out(value)`` once.

    ``__JSON_0__``, ``__JSON_1__`` ... in ``case_js`` stand for ``values``, each written as JSON.
    """
    case_js = re.sub(
        r"__JSON_(\d+)__",
        lambda found: json.dumps(values[int(found.group(1))]),
        case_js,
    )
    stdout = _run_node(_settings_manager_harness(PRELUDE + case_js))
    # Not splitlines(): it also cuts at U+0085, U+2028 and U+2029, which JSON.stringify leaves as they are.
    lines = [line for line in stdout.split("\n") if line.startswith("RESULT ")]
    assert len(lines) == 1, stdout
    return json.loads(lines[0][len("RESULT ") :])


# --------------------------------------------------------------------------------------------------
# (B) The readers agree with prompt_switching.py
# --------------------------------------------------------------------------------------------------


def repeat(character: str, count: int) -> dict[str, Any]:
    """A long text as a recipe: Node's command line is too short for 100,000 characters."""
    return {"$repeat": [character, count]}


def concat(*parts: Any) -> dict[str, Any]:
    return {"$concat": list(parts)}


def resolve(value: Any) -> Any:
    """The text a recipe stands for (Node does the same in ``PRELUDE``)."""
    if isinstance(value, list):
        return [resolve(item) for item in value]
    if isinstance(value, dict):
        if "$repeat" in value:
            character, count = value["$repeat"]
            return character * count
        if "$concat" in value:
            return "".join(resolve(part) for part in value["$concat"])
        return {key: resolve(item) for key, item in value.items()}
    return value


FOLLOWUP_SAMPLES: list[Any] = [
    [],
    ["a"],
    ["a", "b", "c"],
    ["  a  ", "\nb\n"],
    ["", " ", "\t", "\u00a0", "\u3000", "\u2028", "\x1c", "\x85"],
    ["\u200b"],
    ["\ufeff"],
    ["a", 1, None, True, ["x"], {"k": "v"}, "b"],
    "single",
    "  ",
    "",
    None,
    5,
    True,
    {"a": "b"},
    ["a"] * 25,
    [" "] * 5 + ["x"] * 25,
    [repeat("x", 100_001)],
    [repeat("😀", 100_001)],
    [concat(repeat("😀", 50_000), repeat("x", 50_001))],
    [repeat("x", 100_000)],
    ["\ud800"],
    ["a\u2028b", "\u0085c"],
]

PRESET_SAMPLES: list[Any] = [
    [],
    [{}],
    [{"phase": ""}],
    [{"phase": "review"}],
    [{"phase": " Review ", "label": " Auth ", "suffix": "\nS "}],
    [{"suffix": "x"}],
    [{"suffix": "  "}],
    [{"phase": "   ", "label": "\u3000"}],
    [{"phase": 5, "label": None, "suffix": ["x"]}],
    [{"phase": "a", "extra": 1}],
    {"phase": "a"},
    {"suffix": "x"},
    "x",
    None,
    5,
    True,
    [1, "a", None, {"phase": "a"}],
    [{"phase": "a"}] * 25,
    [{}] * 5 + [{"phase": "a"}] * 25,
    [{"phase": "p" * 40, "label": "l" * 40}],
    [{"phase": "😀" * 40, "label": "😀" * 20}],
    [{"suffix": repeat("x", 100_001)}],
    [{"suffix": repeat("😀", 100_001)}],
    [{"phase": "\u00a0 a \u3000"}],
    [{"phase": "\ufeffa"}],
    [{"phase": "\ud800"}],
]

MODE_SAMPLES: list[Any] = [
    "escalate",
    "rotate",
    " ROTATE ",
    "Rotate\n",
    "\u00a0rotate\u00a0",
    "\ufeffrotate",
    "",
    "  ",
    None,
    5,
    True,
    [],
    {},
    "rotat",
    "rotate!",
    "ｒｏｔａｔｅ",
    "ESCALATE",
    "eſcalate",
]


@needs_node
class TestTheReadersAgreeWithPython:
    def test_the_followups_agree_sample_by_sample(self) -> None:
        answer = run_page(
            f"""
            const samples = {json.dumps(FOLLOWUP_SAMPLES)}.map(resolve);
            out(samples.map((sample) => exported._promptFollowups(sample)));
            """
        )
        for sample, page in zip(FOLLOWUP_SAMPLES, answer, strict=True):
            assert page == prompt_switching.normalize_resubmit_followups(
                resolve(sample)
            ), repr(sample)[:60]

    def test_the_presets_agree_sample_by_sample(self) -> None:
        answer = run_page(
            f"""
            const samples = {json.dumps(PRESET_SAMPLES)}.map(resolve);
            out(samples.map((sample) => exported._promptPresets(sample)));
            """
        )
        for sample, page in zip(PRESET_SAMPLES, answer, strict=True):
            assert page == prompt_switching.normalize_suffix_presets(resolve(sample)), (
                repr(sample)[:60]
            )

    def test_the_mode_agrees_sample_by_sample(self) -> None:
        answer = run_page(
            f"""
            const samples = {json.dumps(MODE_SAMPLES)};
            out(samples.map((sample) => exported._promptMode(sample)));
            """
        )
        for sample, page in zip(MODE_SAMPLES, answer, strict=True):
            assert page == prompt_switching.normalize_resubmit_mode(sample), repr(
                sample
            )

    def test_the_white_space_is_the_white_space_of_python_for_every_code_point(
        self,
    ) -> None:
        answer = run_page(
            """
            const blank = [];
            const trimmed = [];
            for (let code = 0; code < 0x10000; code += 1) {
              const character = String.fromCharCode(code);
              if (exported._promptFollowups([character]).length === 0) blank.push(code);
              const phase = exported._promptPresets([{ phase: character + 'x' }]);
              trimmed.push(phase.length ? phase[0].phase.length : -1);
            }
            out({ blank, trimmed });
            """
        )
        blank = [
            code
            for code in range(0x10000)
            if not prompt_switching.normalize_resubmit_followups([chr(code)])
        ]
        assert answer["blank"] == blank
        assert 0x20 in blank and 0xA0 in blank and 0x3000 in blank
        assert 0xFEFF not in blank and 0x200B not in blank
        trimmed = []
        for code in range(0x10000):
            kept = prompt_switching.normalize_suffix_presets(
                [{"phase": chr(code) + "x"}]
            )
            trimmed.append(len(kept[0]["phase"]) if kept else -1)
        assert answer["trimmed"] == trimmed

    def test_a_limit_counts_code_points_and_not_utf16_units(self) -> None:
        answer = run_page(
            f"""
            const sentence = '😀'.repeat({prompt_switching.PROMPT_TEXT_MAX_LENGTH + 3});
            const phase = '😀'.repeat({task_constants.LOOP_LABEL_MAX_LENGTH + 3});
            const label = '😀'.repeat({task_constants.HEADER_LABEL_MAX_LENGTH + 3});
            const followups = exported._promptFollowups([sentence]);
            const presets = exported._promptPresets([{{ phase, label, suffix: sentence }}]);
            out({{
              sentence: Array.from(followups[0]).length,
              phase: Array.from(presets[0].phase).length,
              label: Array.from(presets[0].label).length,
              suffix: Array.from(presets[0].suffix).length,
              broken: [followups[0], presets[0].phase, presets[0].label, presets[0].suffix]
                .some((text) => /[\\ud800-\\udbff](?![\\udc00-\\udfff])|(?<![\\ud800-\\udbff])[\\udc00-\\udfff]/.test(text)),
            }});
            """
        )
        assert answer == {
            "sentence": prompt_switching.PROMPT_TEXT_MAX_LENGTH,
            "phase": task_constants.LOOP_LABEL_MAX_LENGTH,
            "label": task_constants.HEADER_LABEL_MAX_LENGTH,
            "suffix": prompt_switching.PROMPT_TEXT_MAX_LENGTH,
            "broken": False,
        }

    def test_the_limits_of_the_page_are_the_limits_of_the_server(self) -> None:
        answer = run_page(
            """
            out({
              modes: exported.RESUBMIT_MODES,
              followups: exported.RESUBMIT_FOLLOWUPS_MAX,
              presets: exported.SUFFIX_PRESETS_MAX,
              text: exported.PROMPT_TEXT_MAX,
              phase: exported.PRESET_PHASE_MAX,
              label: exported.PRESET_LABEL_MAX,
            });
            """
        )
        assert answer == {
            "modes": list(prompt_switching.RESUBMIT_MODES),
            "followups": prompt_switching.RESUBMIT_FOLLOWUPS_MAX,
            "presets": prompt_switching.SUFFIX_PRESETS_MAX,
            "text": prompt_switching.PROMPT_TEXT_MAX_LENGTH,
            "phase": task_constants.LOOP_LABEL_MAX_LENGTH,
            "label": task_constants.HEADER_LABEL_MAX_LENGTH,
        }

    def test_what_the_page_reads_is_never_refused_by_the_server(self) -> None:
        answer = run_page(
            f"""
            out({{
              followups: {json.dumps(FOLLOWUP_SAMPLES)}.map(resolve).map((s) => exported._promptFollowups(s)),
              presets: {json.dumps(PRESET_SAMPLES)}.map(resolve).map((s) => exported._promptPresets(s)),
              modes: {json.dumps(MODE_SAMPLES)}.map((s) => exported._promptMode(s)),
            }});
            """
        )
        for value in answer["followups"]:
            assert prompt_switching.unusable_fields({"resubmit_followups": value}) == []
        for value in answer["presets"]:
            assert (
                prompt_switching.unusable_fields({"prompt_suffix_presets": value}) == []
            )
        for value in answer["modes"]:
            assert prompt_switching.unusable_fields({"resubmit_mode": value}) == []

    def test_a_reader_leaves_what_it_has_read_as_it_is(self) -> None:
        answer = run_page(
            f"""
            const followups = {json.dumps(FOLLOWUP_SAMPLES)}.map(resolve).map((s) => exported._promptFollowups(s));
            const presets = {json.dumps(PRESET_SAMPLES)}.map(resolve).map((s) => exported._promptPresets(s));
            out({{
              followups: followups.map((v) => JSON.stringify(exported._promptFollowups(v)) === JSON.stringify(v)),
              presets: presets.map((v) => JSON.stringify(exported._promptPresets(v)) === JSON.stringify(v)),
            }});
            """
        )
        assert all(answer["followups"]) and all(answer["presets"])

    def test_the_readers_do_not_change_what_they_were_given(self) -> None:
        answer = run_page(
            """
            const followups = ['  a  ', '', 'b'];
            const presets = [{ phase: ' p ', label: '', suffix: ' s ' }, {}];
            const before = JSON.stringify([followups, presets]);
            exported._promptFollowups(followups);
            exported._promptPresets(presets);
            out(JSON.stringify([followups, presets]) === before);
            """
        )
        assert answer is True


# --------------------------------------------------------------------------------------------------
# (C) The page
# --------------------------------------------------------------------------------------------------

PAGE_PRESETS = [
    {"phase": "review", "label": "", "suffix": "\nCheck the diff"},
    {"phase": "", "label": "Auth", "suffix": ""},
    {"phase": "plan", "label": "Auth", "suffix": "Plan first"},
]


@needs_node
class TestLoading:
    def test_the_three_settings_are_read_through_the_readers(self) -> None:
        loaded = run_page(
            """
            const manager = new exported.SettingsManager();
            const promise = manager.loadFeedbackConfig();
            sandbox.__fetchCalls[0].resolve({
              status: 'success',
              config: {
                frontend_countdown: 60, resubmit_prompt: 'P', prompt_suffix: 'S',
                resubmit_followups: ['a', '  ', 5, 'b'],
                resubmit_mode: ' Rotate ',
                prompt_suffix_presets: [{ phase: ' p ', label: '', suffix: 's' }, {}, 3],
              },
            });
            const config = await promise;
            out({ url: sandbox.__fetchCalls[0].url, config });
            """
        )
        assert loaded["url"] == "/api/get-feedback-prompts"
        config = loaded["config"]
        assert config["resubmit_followups"] == ["a", "b"]
        assert config["resubmit_mode"] == "rotate"
        assert config["prompt_suffix_presets"] == [
            {"phase": "p", "label": "", "suffix": "s"}
        ]
        assert (config["frontend_countdown"], config["resubmit_prompt"]) == (60, "P")
        assert config["prompt_suffix"] == "S"

    def test_an_old_server_that_has_none_of_the_keys_gives_the_defaults(self) -> None:
        config = run_page(
            """
            const manager = new exported.SettingsManager();
            const promise = manager.loadFeedbackConfig();
            sandbox.__fetchCalls[0].resolve({
              status: 'success', config: { frontend_countdown: 60, resubmit_prompt: 'P', prompt_suffix: 'S' },
            });
            out(await promise);
            """
        )
        assert config["resubmit_followups"] == []
        assert config["resubmit_mode"] == "escalate"
        assert config["prompt_suffix_presets"] == []

    @pytest.mark.parametrize(
        "how",
        [
            "sandbox.__fetchCalls[0].reject(new Error('network down'))",
            "sandbox.__fetchCalls[0].resolve({ status: 'success', config: {} }, false)",
            "sandbox.__fetchCalls[0].resolve({ status: 'error' })",
            "sandbox.__fetchCalls[0].resolve({ status: 'success' })",
        ],
        ids=["network", "http_error", "status_error", "no_config"],
    )
    def test_a_server_that_fails_gives_the_defaults_for_all_of_them(
        self, how: str
    ) -> None:
        config = run_page(
            f"""
            const manager = new exported.SettingsManager();
            const promise = manager.loadFeedbackConfig();
            {how};
            out(await promise);
            """
        )
        assert config == {
            "frontend_countdown": 240,
            "resubmit_prompt": "",
            "prompt_suffix": "",
            "resubmit_followups": [],
            "resubmit_mode": "escalate",
            "prompt_suffix_presets": [],
        }


@needs_node
class TestDrawingTheRows:
    def test_the_followups_are_drawn_with_their_titles_and_buttons(self) -> None:
        shown = run_page(
            """
            newManager(follow('A', 'B', 'C'));
            const rows = Array.from(rowsOf('followups'));
            out(rows.map((row) => ({
              tag: row.tagName, cls: row.className,
              title: titleOf(row).textContent,
              text: boxesOf(row).text.value,
              label: boxesOf(row).text.getAttribute('aria-label'),
              buttons: buttonsOf(row).map((b) => [
                b.getAttribute('data-action'), b.getAttribute('aria-label'),
                b.getAttribute('title'), b.getAttribute('aria-disabled')]),
            })));
            """
        )
        assert [row["text"] for row in shown] == ["A", "B", "C"]
        assert {row["tag"] for row in shown} == {"LI"}
        assert {row["cls"] for row in shown} == {"prompt-row"}
        # the resubmit prompt is round 1: the first sentence is round 2
        assert [row["title"] for row in shown] == [
            "settings.followupRound|number=2",
            "settings.followupRound|number=3",
            "settings.followupRound|number=4",
        ]
        assert [row["label"] for row in shown] == [row["title"] for row in shown]
        for index, row in enumerate(shown):
            number = index + 2
            assert row["buttons"] == [
                [
                    "up",
                    f"settings.followupMoveUp|number={number}",
                    f"settings.followupMoveUp|number={number}",
                    "true" if index == 0 else "false",
                ],
                [
                    "down",
                    f"settings.followupMoveDown|number={number}",
                    f"settings.followupMoveDown|number={number}",
                    "true" if index == 2 else "false",
                ],
                [
                    "remove",
                    f"settings.followupRemove|number={number}",
                    f"settings.followupRemove|number={number}",
                    None,
                ],
            ]

    def test_the_lines_are_drawn_with_their_titles_captions_and_boxes(self) -> None:
        shown = run_page(
            """
            newManager({ prompt_suffix_presets: __JSON_0__ });
            const rows = Array.from(rowsOf('presets'));
            out(rows.map((row) => {
              const boxes = boxesOf(row);
              return {
                title: titleOf(row).textContent,
                group: row.children[1].getAttribute('aria-label'),
                role: row.children[1].getAttribute('role'),
                values: [boxes.phase.value, boxes.label.value, boxes.suffix.value],
                tags: [boxes.phase.tagName, boxes.label.tagName, boxes.suffix.tagName],
                captions: [
                  row.children[1].children[0].children[0].children[0].textContent,
                  row.children[1].children[0].children[1].children[0].textContent,
                  row.children[1].children[1].children[0].textContent,
                ],
                placeholders: [boxes.phase, boxes.label, boxes.suffix].map((b) => b.getAttribute('placeholder')),
              };
            }));
            """,
            PAGE_PRESETS,
        )
        assert [row["values"] for row in shown] == [
            [item["phase"], item["label"], item["suffix"]] for item in PAGE_PRESETS
        ]
        # a line is line 1, 2, 3 (there is no round 1 to count first)
        assert [row["title"] for row in shown] == [
            "settings.presetLine|number=1",
            "settings.presetLine|number=2",
            "settings.presetLine|number=3",
        ]
        for row in shown:
            assert row["group"] == row["title"]
            assert row["role"] == "group"
            assert row["tags"] == ["INPUT", "INPUT", "TEXTAREA"]
            assert row["captions"] == [
                "settings.presetPhase",
                "settings.presetLabel",
                "settings.presetSuffix",
            ]
            assert row["placeholders"] == [
                "settings.presetPhasePlaceholder",
                "settings.presetLabelPlaceholder",
                "settings.presetSuffixPlaceholder",
            ]

    def test_the_buttons_of_the_lines_use_the_keys_of_the_lines(self) -> None:
        shown = run_page(
            """
            newManager({ prompt_suffix_presets: __JSON_0__ });
            out(Array.from(rowsOf('presets')).map((row) =>
              buttonsOf(row).map((b) => b.getAttribute('aria-label'))));
            """,
            PAGE_PRESETS[:2],
        )
        assert shown == [
            [
                "settings.presetMoveUp|number=1",
                "settings.presetMoveDown|number=1",
                "settings.presetRemove|number=1",
            ],
            [
                "settings.presetMoveUp|number=2",
                "settings.presetMoveDown|number=2",
                "settings.presetRemove|number=2",
            ],
        ]

    def test_a_single_row_can_neither_move_up_nor_down(self) -> None:
        states = run_page(
            """
            newManager(follow('only'));
            const [up, down, remove] = buttonsOf(rowsOf('followups')[0]);
            out([up, down, remove].map((b) => b.getAttribute('aria-disabled')));
            """
        )
        assert states == ["true", "true", None]

    def test_the_two_ends_are_marked_and_the_middle_is_not(self) -> None:
        states = run_page(
            """
            newManager(follow('a', 'b', 'c', 'd'));
            out(Array.from(rowsOf('followups')).map((row) => [
              buttonsOf(row)[0].getAttribute('aria-disabled'),
              buttonsOf(row)[1].getAttribute('aria-disabled')]));
            """
        )
        assert states == [
            ["true", "false"],
            ["false", "false"],
            ["false", "false"],
            ["false", "true"],
        ]

    def test_the_counts_the_badges_and_the_empty_notes_follow_the_rows(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ ...follow('a', 'b'), prompt_suffix_presets: [] });
            const read = () => ({
              count: [elements['resubmit-followups-count'].textContent, elements['suffix-presets-count'].textContent],
              badge: [elements['resubmit-followups-badge'].textContent, elements['resubmit-followups-badge'].hidden,
                      elements['suffix-presets-badge'].hidden],
              empty: [elements['resubmit-followups-empty'].hidden, elements['suffix-presets-empty'].hidden],
              add: [addButton('followups').disabled, addButton('presets').disabled],
            });
            out(read());
            """
        )
        assert shown == {
            "count": [
                "settings.promptListCount|count=2,max=20",
                "settings.promptListCount|count=0,max=20",
            ],
            "badge": ["2", False, True],
            "empty": [True, False],
            "add": [False, False],
        }

    def test_the_add_button_is_off_when_the_list_is_full(self) -> None:
        shown = run_page(
            """
            const full = Array.from({ length: 20 }, (_, n) => 's' + n);
            newManager(follow(...full));
            out({ rows: rowsOf('followups').length, add: addButton('followups').disabled,
                  badge: elements['resubmit-followups-badge'].textContent,
                  count: elements['resubmit-followups-count'].textContent });
            """
        )
        assert shown == {
            "rows": 20,
            "add": True,
            "badge": "20",
            "count": "settings.promptListCount|count=20,max=20",
        }

    def test_the_mode_select_shows_the_mode(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ resubmit_mode: ' ROTATE ' });
            const first = elements['feedback-resubmit-mode'].value;
            manager.feedbackConfig = { resubmit_mode: 'bogus' };
            manager.updateFeedbackUI();
            out([first, elements['feedback-resubmit-mode'].value]);
            """
        )
        assert shown == ["rotate", "escalate"]

    def test_a_copy_that_holds_raw_values_is_drawn_through_the_readers(self) -> None:
        # The loader reads the values before it keeps the copy.  The drawing reads them again, so a
        # copy that came any other way cannot put a blank row, a row of the wrong kind or a 21st row
        # on the page.
        shown = run_page(
            """
            const manager = newManager({});
            manager.feedbackConfig = {
              resubmit_followups: ['a', '', '   ', 5, null, ['x'], 'b '],
              prompt_suffix_presets: [{ phase: ' P ', label: 5, suffix: 'S' }, {}, 7, null],
            };
            manager.updateFeedbackUI();
            out({ followups: valuesOf('followups'), presets: valuesOf('presets'),
                  count: elements['resubmit-followups-count'].textContent });
            """
        )
        assert shown == {
            "followups": ["a", "b "],
            "presets": [{"phase": "P", "label": "", "suffix": "S"}],
            "count": "settings.promptListCount|count=2,max=20",
        }

    def test_the_badge_is_there_from_the_first_row_on(self) -> None:
        seen = run_page(
            """
            const manager = newManager({});
            const badge = elements['resubmit-followups-badge'];
            const seen = [[badge.hidden, badge.textContent]];
            for (const config of [follow('a'), follow('a', 'b'), {}]) {
              manager.feedbackConfig = config;
              manager.updateFeedbackUI();
              seen.push([badge.hidden, badge.textContent]);
            }
            out(seen);
            """
        )
        assert seen == [[True, "0"], [False, "1"], [False, "2"], [True, "0"]]

    def test_the_arrows_point_the_way_the_buttons_say_and_the_cross_is_a_cross(
        self,
    ) -> None:
        icons = run_page(
            """
            newManager(follow('a'));
            const [up, down, remove] = buttonsOf(rowsOf('followups')[0]);
            const shapes = (button) => button.children[0].children.map(
              (shape) => ({ tag: shape.tagName, ...shape.attributes }));
            out({ up: shapes(up), down: shapes(down), remove: shapes(remove),
                  box: up.children[0].attributes.viewBox });
            """
        )
        assert icons["box"] == "0 0 24 24"

        def corners(shape: dict[str, str]) -> list[tuple[int, int]]:
            numbers = [int(number) for number in shape["points"].split()]
            return list(zip(numbers[0::2], numbers[1::2], strict=True))

        for name, higher in (("up", True), ("down", False)):
            (shape,) = icons[name]
            assert shape["tag"] == "POLYLINE", name
            first, middle, last = corners(shape)
            assert first[1] == last[1], "the two ends are level"
            assert (
                first[0] != last[0]
                and sorted([first[0], middle[0], last[0]])[1] == middle[0]
            )
            # y grows downwards: the tip of an arrow that points up is the highest point
            assert (middle[1] < first[1]) is higher, name
            assert all(
                0 <= value <= 24 for point in (first, middle, last) for value in point
            )

        lines = icons["remove"]
        assert [line["tag"] for line in lines] == ["LINE", "LINE"]
        ends = [
            {(int(line["x1"]), int(line["y1"])), (int(line["x2"]), int(line["y2"]))}
            for line in lines
        ]
        assert ends[0] != ends[1], "two different lines"
        points = ends[0] | ends[1]
        assert len(points) == 4, "four corners"
        assert len({x for x, _ in points}) == 2 and len({y for _, y in points}) == 2, (
            "the corners of a square"
        )
        for end in ends:
            assert len({x for x, _ in end}) == 2 and len({y for _, y in end}) == 2, (
                "each line is a diagonal"
            )
        assert all(0 <= value <= 24 for x, y in points for value in (x, y))

    def test_drawing_again_replaces_the_rows_and_does_not_add_to_them(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a', 'b'));
            manager.updateFeedbackUI();
            manager.updateFeedbackUI();
            out(valuesOf('followups'));
            """
        )
        assert shown == ["a", "b"]

    def test_no_settings_at_all_draws_two_empty_lists(self) -> None:
        shown = run_page(
            """
            const manager = new exported.SettingsManager();
            manager.settings = { ...manager.defaultSettings };
            manager.feedbackConfig = null;
            manager.updateFeedbackUI();
            out({ followups: rowsOf('followups').length, presets: rowsOf('presets').length,
                  mode: elements['feedback-resubmit-mode'].value });
            """
        )
        assert shown == {"followups": 0, "presets": 0, "mode": "escalate"}

    def test_a_row_the_person_left_empty_is_not_drawn_again(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a'));
            addButton('followups').dispatch('click');
            const withBlank = rowsOf('followups').length;
            manager.updateFeedbackUI();
            out([withBlank, rowsOf('followups').length]);
            """
        )
        assert shown == [2, 1]

    def test_a_row_has_the_shape_the_style_and_a_reader_of_the_screen_expect(
        self,
    ) -> None:
        shape = run_page(
            """
            newManager({ ...follow('a'), prompt_suffix_presets: [{ phase: 'p', label: 'l', suffix: 's' }] });
            const describe = (node) => ({
              tag: node.tagName, cls: node.className,
              children: node.children.map(describe),
              attributes: node.attributes,
            });
            out({ followup: describe(rowsOf('followups')[0]), preset: describe(rowsOf('presets')[0]) });
            """
        )
        row = shape["followup"]
        assert (row["tag"], row["cls"]) == ("LI", "prompt-row")
        head, boxes = row["children"]
        assert (head["tag"], head["cls"]) == ("DIV", "prompt-row-head")
        title, actions = head["children"]
        assert (title["tag"], title["cls"]) == ("SPAN", "prompt-row-title")
        assert (actions["tag"], actions["cls"]) == ("DIV", "prompt-row-actions")
        assert [
            button["attributes"]["data-action"] for button in actions["children"]
        ] == [
            "up",
            "down",
            "remove",
        ]
        for button in actions["children"]:
            assert button["tag"] == "BUTTON"
            assert button["cls"] == "prompt-row-btn"
            assert button["attributes"]["type"] == "button", "never a submit button"
            (icon,) = button["children"]
            assert icon["tag"] == "SVG"
            assert icon["attributes"]["aria-hidden"] == "true"
            assert icon["attributes"]["focusable"] == "false"
            assert icon["attributes"]["class"] == "prompt-row-icon"
            assert icon["children"], "the icon is drawn"
        assert (boxes["tag"], boxes["cls"]) == ("DIV", "prompt-row-boxes")
        (sentence,) = boxes["children"]
        assert sentence["tag"] == "TEXTAREA"
        assert sentence["cls"] == "setting-input"

        line = shape["preset"]
        _, group = line["children"]
        assert group["attributes"]["role"] == "group"
        conditions, suffix = group["children"]
        assert conditions["cls"] == "prompt-preset-conditions"
        for field, tag in zip(conditions["children"], ("INPUT", "INPUT"), strict=True):
            assert (field["tag"], field["cls"]) == ("LABEL", "prompt-field")
            caption, box = field["children"]
            assert (caption["tag"], caption["cls"]) == ("SPAN", "prompt-field-title")
            assert (box["tag"], box["cls"]) == (tag, "setting-input")
        assert (suffix["tag"], suffix["cls"]) == ("LABEL", "prompt-field")
        assert [child["tag"] for child in suffix["children"]] == ["SPAN", "TEXTAREA"]


@needs_node
class TestTheBoxes:
    def test_the_followup_box_has_the_limit_the_size_and_a_description(self) -> None:
        attributes = run_page(
            """
            newManager(follow('a'));
            out(boxesOf(rowsOf('followups')[0]).text.attributes);
            """
        )
        assert attributes["maxlength"] == str(prompt_switching.PROMPT_TEXT_MAX_LENGTH)
        assert attributes["rows"] == "2"
        assert attributes["aria-describedby"] == "resubmit-followups-intro"
        assert "type" not in attributes

    def test_the_line_boxes_have_the_limits_of_the_task_side(self) -> None:
        attributes = run_page(
            """
            newManager({ prompt_suffix_presets: [{ phase: 'p', label: 'l', suffix: 's' }] });
            const boxes = boxesOf(rowsOf('presets')[0]);
            out({ phase: boxes.phase.attributes, label: boxes.label.attributes, suffix: boxes.suffix.attributes });
            """
        )
        assert attributes["phase"]["maxlength"] == str(
            task_constants.LOOP_LABEL_MAX_LENGTH
        )
        assert attributes["label"]["maxlength"] == str(
            task_constants.HEADER_LABEL_MAX_LENGTH
        )
        assert attributes["suffix"]["maxlength"] == str(
            prompt_switching.PROMPT_TEXT_MAX_LENGTH
        )
        assert attributes["suffix"]["rows"] == "2"
        for name in ("phase", "label", "suffix"):
            assert attributes[name]["aria-describedby"] == "suffix-presets-intro"
        for name in ("phase", "label"):
            assert attributes[name]["type"] == "text"
            assert attributes[name]["autocomplete"] == "off"
            assert attributes[name]["autocapitalize"] == "off"
            assert attributes[name]["autocorrect"] == "off"
            assert attributes[name]["spellcheck"] == "false"

    def test_every_box_keeps_the_text_exactly_as_it_was_given(self) -> None:
        values = run_page(
            """
            const text = '\\n  keep my spaces  \\n';
            newManager({ ...follow(text), prompt_suffix_presets: [{ phase: ' p ', label: 'l', suffix: text }] });
            out({ followup: valuesOf('followups')[0], line: valuesOf('presets')[0] });
            """
        )
        assert values["followup"] == "\n  keep my spaces  \n"
        # the conditions are stored without their outer white space; the suffix is not
        assert values["line"] == {
            "phase": "p",
            "label": "l",
            "suffix": "\n  keep my spaces  \n",
        }


@needs_node
class TestEditing:
    def test_typing_a_sentence_queues_the_list_as_the_server_will_keep_it(
        self,
    ) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a', 'b', 'c'));
            type(boxesOf(rowsOf('followups')[1]).text, '   ');
            out({ pending: pending(manager), rows: valuesOf('followups') });
            """
        )
        # the blank sentence is not sent; the box still holds what was typed
        assert shown["pending"] == {"resubmit_followups": ["a", "c"]}
        assert shown["rows"] == ["a", "   ", "c"]

    def test_a_sentence_is_sent_as_typed_with_its_line_breaks(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a'));
            type(boxesOf(rowsOf('followups')[0]).text, '\\n  Please look again.  \\n');
            out(pending(manager));
            """
        )
        assert shown == {"resubmit_followups": ["\n  Please look again.  \n"]}

    def test_typing_in_a_line_queues_the_lines_as_the_server_will_keep_them(
        self,
    ) -> None:
        shown = run_page(
            """
            const manager = newManager({ prompt_suffix_presets: [__JSON_0__, __JSON_1__] });
            type(boxesOf(rowsOf('presets')[0]).suffix, '\\nNew suffix ');
            out(pending(manager));
            """,
            PAGE_PRESETS[0],
            PAGE_PRESETS[1],
        )
        assert shown == {
            "prompt_suffix_presets": [
                {"phase": "review", "label": "", "suffix": "\nNew suffix "},
                {"phase": "", "label": "Auth", "suffix": ""},
            ]
        }

    def test_a_line_with_nothing_in_it_is_not_sent_and_a_suffix_alone_is(
        self,
    ) -> None:
        shown = run_page(
            """
            const manager = newManager({ prompt_suffix_presets: [__JSON_0__, __JSON_1__] });
            const [first, second] = Array.from(rowsOf('presets')).map(boxesOf);
            type(first.suffix, '');
            type(first.phase, '');
            const emptied = pending(manager).prompt_suffix_presets;
            type(second.suffix, 'only a suffix');
            type(second.label, '');
            out({ emptied, alone: pending(manager).prompt_suffix_presets });
            """,
            {"phase": "p", "label": "", "suffix": "s"},
            PAGE_PRESETS[1],
        )
        assert shown["emptied"] == [{"phase": "", "label": "Auth", "suffix": ""}]
        assert shown["alone"] == [{"phase": "", "label": "", "suffix": "only a suffix"}]

    def test_leaving_a_condition_box_shows_what_the_server_keeps(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ prompt_suffix_presets: [__JSON_0__] });
            const boxes = boxesOf(rowsOf('presets')[0]);
            leave(boxes.phase, '   review \\u3000');
            leave(boxes.label, '\\u00a0Auth\\u00a0');
            out({ phase: boxes.phase.value, label: boxes.label.value, queued: pending(manager) });
            """,
            {"phase": "p", "label": "l", "suffix": "s"},
        )
        assert shown["phase"] == "review"
        assert shown["label"] == "Auth"
        assert shown["queued"]["prompt_suffix_presets"][0]["phase"] == "review"
        assert shown["queued"]["prompt_suffix_presets"][0]["label"] == "Auth"

    def test_a_condition_box_cuts_at_the_limit_in_code_points(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ prompt_suffix_presets: [__JSON_0__] });
            const boxes = boxesOf(rowsOf('presets')[0]);
            leave(boxes.phase, '😀'.repeat(40));
            leave(boxes.label, '😀'.repeat(30));
            out({ phase: Array.from(boxes.phase.value).length, label: Array.from(boxes.label.value).length });
            """,
            {"phase": "p", "label": "l", "suffix": "s"},
        )
        assert shown == {
            "phase": task_constants.LOOP_LABEL_MAX_LENGTH,
            "label": task_constants.HEADER_LABEL_MAX_LENGTH,
        }

    def test_a_child_of_the_list_that_is_not_a_row_of_ours_is_left_out_of_the_save(
        self,
    ) -> None:
        saved = run_page(
            """
            const manager = newManager({ ...follow('a'), prompt_suffix_presets: [__JSON_0__] });
            for (const kind of ['followups', 'presets']) {
              listOf(kind).appendChild(sandbox.document.createElement('li'));
            }
            type(boxesOf(rowsOf('followups')[0]).text, 'b');
            type(boxesOf(rowsOf('presets')[0]).suffix, 'T');
            out(pending(manager));
            """,
            PAGE_PRESETS[0],
        )
        assert saved == {
            "resubmit_followups": ["b"],
            "prompt_suffix_presets": [{**PAGE_PRESETS[0], "suffix": "T"}],
        }

    def test_the_text_in_a_box_is_not_changed_while_the_person_is_typing(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ prompt_suffix_presets: [__JSON_0__] });
            const boxes = boxesOf(rowsOf('presets')[0]);
            type(boxes.phase, ' still typing ');
            out(boxes.phase.value);
            """,
            {"phase": "p", "label": "l", "suffix": "s"},
        )
        assert shown == " still typing "

    def test_both_lists_and_the_mode_go_out_in_one_save(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ ...follow('a'), prompt_suffix_presets: [__JSON_0__] });
            type(boxesOf(rowsOf('followups')[0]).text, 'a2');
            type(boxesOf(rowsOf('presets')[0]).suffix, 's2');
            elements['feedback-resubmit-mode'].value = 'rotate';
            elements['feedback-resubmit-mode'].dispatch('change');
            const call = await flushSave(manager);
            out({ url: call.url, body: call.body, calls: sandbox.__fetchCalls.length });
            """,
            {"phase": "p", "label": "l", "suffix": "s"},
        )
        assert shown["url"] == "/api/update-feedback-config"
        assert shown["calls"] == 1
        assert shown["body"] == {
            "resubmit_followups": ["a2"],
            "prompt_suffix_presets": [{"phase": "p", "label": "l", "suffix": "s2"}],
            "resubmit_mode": "rotate",
        }

    def test_a_saved_list_is_what_the_page_remembers_afterwards(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a'));
            type(boxesOf(rowsOf('followups')[0]).text, 'b');
            const call = await flushSave(manager);
            call.resolve({ status: 'success' });
            await sandbox.__flushMicrotasks(8);
            out(manager.feedbackConfig.resubmit_followups);
            """
        )
        assert shown == ["b"]

    def test_the_mode_select_queues_a_mode_and_nothing_else(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a'));
            const select = elements['feedback-resubmit-mode'];
            select.value = 'rotate';
            select.dispatch('change');
            out(pending(manager));
            """
        )
        assert shown == {"resubmit_mode": "rotate"}

    def test_a_mode_nobody_knows_goes_back_to_the_default_in_the_box_and_in_the_save(
        self,
    ) -> None:
        shown = run_page(
            """
            const manager = newManager({ resubmit_mode: 'rotate' });
            const select = elements['feedback-resubmit-mode'];
            select.value = 'bogus';
            select.dispatch('change');
            out({ shown: select.value, queued: pending(manager) });
            """
        )
        assert shown == {"shown": "escalate", "queued": {"resubmit_mode": "escalate"}}


@needs_node
class TestTheButtons:
    def test_move_up_swaps_the_rows_renumbers_them_and_saves_the_order(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a', 'b', 'c'));
            const second = rowsOf('followups')[1];
            buttonsOf(second)[0].dispatch('click');
            out({
              values: valuesOf('followups'),
              titles: Array.from(rowsOf('followups')).map((r) => titleOf(r).textContent),
              moved: rowsOf('followups')[0] === second,
              disabled: buttonsOf(second).map((b) => b.getAttribute('aria-disabled')),
              pending: pending(manager),
              focusIsTheButton: focusedNode === buttonsOf(second)[0],
            });
            """
        )
        assert shown["values"] == ["b", "a", "c"]
        assert shown["titles"] == [
            "settings.followupRound|number=2",
            "settings.followupRound|number=3",
            "settings.followupRound|number=4",
        ]
        assert shown["moved"] is True, "the same row, moved: what was typed in it stays"
        assert shown["disabled"] == ["true", "false", None], "now the first row"
        assert shown["pending"] == {"resubmit_followups": ["b", "a", "c"]}
        assert shown["focusIsTheButton"] is True

    def test_move_down_swaps_the_rows_and_keeps_the_focus_on_the_button(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a', 'b', 'c'));
            const first = rowsOf('followups')[0];
            buttonsOf(first)[1].dispatch('click');
            out({
              values: valuesOf('followups'),
              moved: rowsOf('followups')[1] === first,
              pending: pending(manager),
              focusIsTheButton: focusedNode === buttonsOf(first)[1],
              up: buttonsOf(first)[0].getAttribute('aria-disabled'),
              title: titleOf(first).textContent,
            });
            """
        )
        assert shown["values"] == ["b", "a", "c"]
        assert shown["moved"] is True
        assert shown["pending"] == {"resubmit_followups": ["b", "a", "c"]}
        assert shown["focusIsTheButton"] is True
        assert shown["up"] == "false"
        assert shown["title"] == "settings.followupRound|number=3"

    def test_the_last_row_moves_down_to_nowhere_and_the_first_up_to_nowhere(
        self,
    ) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a', 'b'));
            const [first, last] = Array.from(rowsOf('followups'));
            buttonsOf(first)[0].dispatch('click');
            buttonsOf(last)[1].dispatch('click');
            out({ values: valuesOf('followups'), pending: pending(manager), timer: manager._feedbackConfigDebounceTimer });
            """
        )
        assert shown == {"values": ["a", "b"], "pending": None, "timer": None}

    def test_moving_the_last_line_down_does_not_throw_and_changes_nothing(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ prompt_suffix_presets: [__JSON_0__, __JSON_1__] });
            const last = rowsOf('presets')[1];
            buttonsOf(last)[1].dispatch('click');
            out(valuesOf('presets').map((v) => v.phase || v.label));
            """,
            PAGE_PRESETS[0],
            PAGE_PRESETS[1],
        )
        assert shown == ["review", "Auth"]

    def test_the_lines_move_and_save_like_the_sentences(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ prompt_suffix_presets: __JSON_0__ });
            buttonsOf(rowsOf('presets')[2])[0].dispatch('click');
            out({ order: valuesOf('presets').map((v) => v.phase || v.label),
                  saved: pending(manager).prompt_suffix_presets.map((v) => v.phase || v.label),
                  titles: Array.from(rowsOf('presets')).map((r) => titleOf(r).textContent) });
            """,
            PAGE_PRESETS,
        )
        assert shown["order"] == ["review", "plan", "Auth"]
        assert shown["saved"] == ["review", "plan", "Auth"]
        assert shown["titles"] == [
            "settings.presetLine|number=1",
            "settings.presetLine|number=2",
            "settings.presetLine|number=3",
        ]

    def test_remove_takes_the_row_away_saves_and_focuses_the_row_that_took_its_place(
        self,
    ) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a', 'b', 'c'));
            const rows = Array.from(rowsOf('followups'));
            buttonsOf(rows[1])[2].dispatch('click');
            out({
              values: valuesOf('followups'),
              pending: pending(manager),
              titles: Array.from(rowsOf('followups')).map((r) => titleOf(r).textContent),
              focusIsNextRow: focusedNode === boxesOf(rows[2]).text,
              count: elements['resubmit-followups-count'].textContent,
              badge: elements['resubmit-followups-badge'].textContent,
            });
            """
        )
        assert shown["values"] == ["a", "c"]
        assert shown["pending"] == {"resubmit_followups": ["a", "c"]}
        assert shown["titles"] == [
            "settings.followupRound|number=2",
            "settings.followupRound|number=3",
        ]
        assert shown["focusIsNextRow"] is True
        assert shown["count"] == "settings.promptListCount|count=2,max=20"
        assert shown["badge"] == "2"

    def test_removing_the_last_row_focuses_the_one_before(self) -> None:
        shown = run_page(
            """
            newManager(follow('a', 'b'));
            const rows = Array.from(rowsOf('followups'));
            buttonsOf(rows[1])[2].dispatch('click');
            out(focusedNode === boxesOf(rows[0]).text);
            """
        )
        assert shown is True

    def test_removing_the_only_row_focuses_the_add_button_and_shows_the_note(
        self,
    ) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a'));
            buttonsOf(rowsOf('followups')[0])[2].dispatch('click');
            out({
              focusIsAdd: focusedNode === addButton('followups'),
              rows: rowsOf('followups').length,
              empty: elements['resubmit-followups-empty'].hidden,
              badgeHidden: elements['resubmit-followups-badge'].hidden,
              pending: pending(manager),
            });
            """
        )
        assert shown == {
            "focusIsAdd": True,
            "rows": 0,
            "empty": False,
            "badgeHidden": True,
            "pending": {"resubmit_followups": []},
        }

    def test_removing_a_line_focuses_its_first_box(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ prompt_suffix_presets: __JSON_0__ });
            const rows = Array.from(rowsOf('presets'));
            buttonsOf(rows[0])[2].dispatch('click');
            out({ focusIsNextRow: focusedNode === boxesOf(rows[1]).phase,
                  saved: pending(manager).prompt_suffix_presets.length });
            """,
            PAGE_PRESETS,
        )
        assert shown == {"focusIsNextRow": True, "saved": 2}

    def test_add_appends_an_empty_row_and_focuses_its_first_box_and_saves_nothing(
        self,
    ) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a'));
            addButton('followups').dispatch('click');
            const rows = Array.from(rowsOf('followups'));
            out({
              values: valuesOf('followups'),
              focus: focusedNode === boxesOf(rows[1]).text,
              title: titleOf(rows[1]).textContent,
              pending: pending(manager),
              count: elements['resubmit-followups-count'].textContent,
              empty: elements['resubmit-followups-empty'].hidden,
            });
            """
        )
        assert shown["values"] == ["a", ""]
        assert shown["focus"] is True
        assert shown["title"] == "settings.followupRound|number=3"
        assert shown["pending"] is None, "an empty row changes nothing the server keeps"
        assert shown["count"] == "settings.promptListCount|count=2,max=20"
        assert shown["empty"] is True

    def test_add_to_an_empty_list_hides_the_note_and_focuses_the_row(self) -> None:
        shown = run_page(
            """
            newManager({});
            const before = elements['suffix-presets-empty'].hidden;
            addButton('presets').dispatch('click');
            const [row] = Array.from(rowsOf('presets'));
            out({ before, after: elements['suffix-presets-empty'].hidden,
                  focus: focusedNode === boxesOf(row).phase,
                  title: titleOf(row).textContent });
            """
        )
        assert shown == {
            "before": False,
            "after": True,
            "focus": True,
            "title": "settings.presetLine|number=1",
        }

    def test_what_is_typed_in_the_new_row_is_saved(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a'));
            addButton('followups').dispatch('click');
            type(boxesOf(rowsOf('followups')[1]).text, 'b');
            out(pending(manager));
            """
        )
        assert shown == {"resubmit_followups": ["a", "b"]}

    def test_the_twenty_first_row_is_refused(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow(...Array.from({ length: 19 }, (_, n) => 's' + n)));
            addButton('followups').dispatch('click');
            const afterTwenty = { rows: rowsOf('followups').length, disabled: addButton('followups').disabled };
            // the disabled button cannot be pressed, but the method must hold the line on its own
            manager._addPromptRow('followups');
            out({ afterTwenty, rows: rowsOf('followups').length });
            """
        )
        assert shown == {"afterTwenty": {"rows": 20, "disabled": True}, "rows": 20}

    def test_removing_a_row_of_a_full_list_gives_the_add_button_back(self) -> None:
        shown = run_page(
            """
            newManager(follow(...Array.from({ length: 20 }, (_, n) => 's' + n)));
            const before = addButton('followups').disabled;
            buttonsOf(rowsOf('followups')[0])[2].dispatch('click');
            out([before, addButton('followups').disabled]);
            """
        )
        assert shown == [True, False]

    def test_the_add_button_of_the_lines_adds_a_line(self) -> None:
        shown = run_page(
            """
            newManager({ prompt_suffix_presets: [__JSON_0__] });
            addButton('presets').dispatch('click');
            out(valuesOf('presets'));
            """,
            PAGE_PRESETS[0],
        )
        assert shown == [PAGE_PRESETS[0], {"phase": "", "label": "", "suffix": ""}]

    def test_a_press_on_a_button_of_a_row_that_is_gone_does_nothing(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a', 'b'));
            const [first] = Array.from(rowsOf('followups'));
            const removeFirst = buttonsOf(first)[2];
            removeFirst.dispatch('click');
            manager._cancelPendingFeedbackConfigUiSave();
            removeFirst.dispatch('click');
            buttonsOf(first)[0].dispatch('click');
            out({ values: valuesOf('followups'), pending: pending(manager) });
            """
        )
        assert shown == {"values": ["b"], "pending": None}

    def test_a_list_that_is_not_in_the_page_is_neither_saved_nor_a_reason_to_throw(
        self,
    ) -> None:
        # Nothing was read is not the same as no rows: saving [] would empty the server's list.
        shown = run_page(
            """
            const manager = newManager(follow('a', 'b'));
            const [first] = Array.from(rowsOf('followups'));
            const box = boxesOf(first).text;
            manager._cancelPendingFeedbackConfigUiSave();
            delete elements['resubmit-followups-list'];
            const attempts = [
              () => manager._savePromptList('followups'),
              () => manager._syncPromptList('followups'),
              () => manager._addPromptRow('followups'),
              () => manager._actOnPromptRow('followups', first, 'remove'),
              () => manager._actOnPromptRow('followups', first, 'up'),
              () => type(box, 'c'),
            ];
            const thrown = attempts.map((attempt) => {
              try { attempt(); return null; } catch (error) { return String(error); }
            });
            out({ thrown, rows: manager._promptRowValues('followups'), pending: pending(manager) });
            """
        )
        assert shown == {"thrown": [None] * 6, "rows": None, "pending": None}

    def test_the_two_lists_do_not_touch_each_other(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ ...follow('a', 'b'), prompt_suffix_presets: [__JSON_0__] });
            buttonsOf(rowsOf('followups')[0])[2].dispatch('click');
            out({ followups: valuesOf('followups'), presets: valuesOf('presets'),
                  pending: Object.keys(pending(manager)) });
            """,
            PAGE_PRESETS[0],
        )
        assert shown == {
            "followups": ["b"],
            "presets": [PAGE_PRESETS[0]],
            "pending": ["resubmit_followups"],
        }


@needs_node
class TestResetAndLanguage:
    def test_a_reset_empties_both_lists_and_the_mode(self) -> None:
        shown = run_page(
            """
            const manager = newManager({
              ...follow('a', 'b'), resubmit_mode: 'rotate', prompt_suffix_presets: __JSON_0__ });
            const done = manager.resetFeedbackConfig();
            await sandbox.__flushMicrotasks(6);
            const call = sandbox.__fetchCalls[sandbox.__fetchCalls.length - 1];
            call.resolve({ status: 'success', defaults: {
              frontend_countdown: 240, resubmit_prompt: 'P', prompt_suffix: 'S',
              resubmit_followups: [], resubmit_mode: 'escalate', prompt_suffix_presets: [] } });
            await done;
            out({ url: call.url, followups: rowsOf('followups').length, presets: rowsOf('presets').length,
                  mode: elements['feedback-resubmit-mode'].value,
                  note: [elements['resubmit-followups-empty'].hidden, elements['suffix-presets-empty'].hidden],
                  statuses });
            """,
            PAGE_PRESETS,
        )
        assert shown["url"] == "/api/reset-feedback-config"
        assert (shown["followups"], shown["presets"], shown["mode"]) == (
            0,
            0,
            "escalate",
        )
        assert shown["note"] == [False, False]
        assert shown["statuses"][-1][1] == "success"

    def test_a_reset_that_fails_leaves_the_rows_alone(self) -> None:
        shown = run_page(
            """
            const manager = newManager({ ...follow('a', 'b'), resubmit_mode: 'rotate' });
            const done = manager.resetFeedbackConfig();
            await sandbox.__flushMicrotasks(6);
            sandbox.__fetchCalls[sandbox.__fetchCalls.length - 1].resolve({ status: 'error', message: 'no' }, false);
            await done;
            out({ values: valuesOf('followups'), mode: elements['feedback-resubmit-mode'].value });
            """
        )
        assert shown == {"values": ["a", "b"], "mode": "rotate"}

    def test_the_confirmation_names_what_is_reset(self) -> None:
        asked = run_page(
            """
            const manager = newManager(follow('a'));
            let asked = '';
            sandbox.confirm = (message) => { asked = message; return false; };
            await manager.resetFeedbackConfig();
            out({ asked, calls: sandbox.__fetchCalls.length, values: valuesOf('followups') });
            """
        )
        assert asked["calls"] == 0, "a refusal sends nothing"
        assert asked["values"] == ["a"]
        for words in ("follow-up", "suffix lines"):
            assert words in asked["asked"]

    def test_switching_the_language_writes_the_texts_again_without_rebuilding(
        self,
    ) -> None:
        shown = run_page(
            """
            const manager = newManager({ ...follow('a', 'b'), prompt_suffix_presets: [__JSON_0__] });
            type(boxesOf(rowsOf('followups')[0]).text, 'typed since');
            const before = { followups: Array.from(rowsOf('followups')), presets: Array.from(rowsOf('presets')) };
            language = 'ZH:';
            manager._refreshLanguageDependentTexts();
            const rows = Array.from(rowsOf('followups'));
            out({
              same: rows.every((row, i) => row === before.followups[i])
                && Array.from(rowsOf('presets')).every((row, i) => row === before.presets[i]),
              typed: valuesOf('followups'),
              title: titleOf(rows[0]).textContent,
              button: buttonsOf(rows[1])[0].getAttribute('aria-label'),
              label: boxesOf(rows[0]).text.getAttribute('aria-label'),
              placeholder: boxesOf(rows[0]).text.getAttribute('placeholder'),
              line: titleOf(rowsOf('presets')[0]).textContent,
              caption: rowsOf('presets')[0].children[1].children[1].children[0].textContent,
              count: elements['resubmit-followups-count'].textContent,
            });
            """,
            PAGE_PRESETS[0],
        )
        assert shown["same"] is True
        assert shown["typed"] == ["typed since", "b"]
        assert shown["title"] == "ZH:settings.followupRound|number=2"
        assert shown["button"] == "ZH:settings.followupMoveUp|number=3"
        assert shown["label"] == shown["title"]
        assert shown["placeholder"] == "ZH:settings.followupPlaceholder"
        assert shown["line"] == "ZH:settings.presetLine|number=1"
        assert shown["caption"] == "ZH:settings.presetSuffix"
        assert shown["count"] == "ZH:settings.promptListCount|count=2,max=20"

    def test_a_missing_list_does_not_stop_the_other_language_refreshes(self) -> None:
        shown = run_page(
            """
            const manager = newManager(follow('a'));
            delete elements['resubmit-followups-list'];
            delete elements['suffix-presets-list'];
            let opened = 0;
            manager.initOpenConfigFileButton = () => { opened += 1; return Promise.resolve(); };
            manager._refreshLanguageDependentTexts();
            out(opened);
            """
        )
        assert shown == 1


# --------------------------------------------------------------------------------------------------
# (D) The markup, the style, the texts
# --------------------------------------------------------------------------------------------------


def _locale(name: str) -> dict[str, Any]:
    data: dict[str, Any] = json.loads(
        (LOCALES / f"{name}.json").read_text(encoding="utf-8")
    )
    return data


def _lookup(tree: dict[str, Any], dotted: str) -> Any:
    node: Any = tree
    for part in dotted.split("."):
        if not isinstance(node, dict) or part not in node:
            return None
        node = node[part]
    return node


def _words(text: str) -> str:
    return " ".join(text.split())


def _inside(node: dict[str, Any], element_id: str) -> bool:
    return any(item["attrs"].get("id") == element_id for item in node["ancestors"])


@pytest.fixture(scope="module")
def page() -> Page:
    parser = Page()
    parser.feed(TEMPLATE.read_text(encoding="utf-8"))
    return parser


FOLDS = {
    "resubmit-followups": ("settings.followupsSummary", "settings.followupsIntro"),
    "suffix-presets": ("settings.presetsSummary", "settings.presetsIntro"),
}
ADD_KEYS = {
    "resubmit-followups": "settings.followupAdd",
    "suffix-presets": "settings.presetAdd",
}
EMPTY_KEYS = {
    "resubmit-followups": "settings.followupEmpty",
    "suffix-presets": "settings.presetEmpty",
}


class TestTheMarkup:
    @pytest.mark.parametrize("name", FOLDS)
    def test_each_fold_is_a_closed_details_with_a_summary_first(
        self, name: str, page: Page
    ) -> None:
        fold = page.by_id[f"{name}-fold"]
        assert fold["tag"] == "details"
        assert "open" not in fold["attrs"]
        assert fold["attrs"]["class"] == "prompt-fold"
        title = [
            node
            for node in page.i18n_nodes
            if node["attrs"].get("data-i18n") == FOLDS[name][0]
        ]
        assert len(title) == 1
        summary = title[0]["ancestors"][-1]
        assert summary["tag"] == "summary"
        assert summary["attrs"]["class"] == "prompt-fold-summary"
        assert summary["ancestors"][-1] is fold, "the summary is the fold's own"

    @pytest.mark.parametrize("name", FOLDS)
    def test_each_fold_is_inside_the_feedback_group_before_the_reset_button(
        self, name: str, page: Page
    ) -> None:
        fold = page.by_id[f"{name}-fold"]
        group = fold["ancestors"][-1]
        assert group["attrs"]["class"] == "setting-group"
        # the group that holds the countdown box and the reset button
        for element_id in ("feedback-countdown", "reset-feedback-config-btn"):
            assert any(item is group for item in page.by_id[element_id]["ancestors"]), (
                element_id
            )
        assert page.order.index(f"{name}-fold") < page.order.index(
            "reset-feedback-config-btn"
        )

    def test_the_followups_come_after_the_resubmit_prompt_and_the_presets_after_the_suffix(
        self, page: Page
    ) -> None:
        order = page.order
        assert (
            order.index("feedback-resubmit-prompt")
            < order.index("resubmit-followups-fold")
            < order.index("feedback-submit-mode-select")
            < order.index("feedback-prompt-suffix")
            < order.index("suffix-presets-fold")
            < order.index("reset-feedback-config-btn")
        )

    @pytest.mark.parametrize("name", FOLDS)
    def test_the_list_is_an_ordered_list_described_by_the_note(
        self, name: str, page: Page
    ) -> None:
        listing = page.by_id[f"{name}-list"]
        assert listing["tag"] == "ol"
        assert listing["attrs"]["class"] == "prompt-list"
        assert listing["attrs"]["aria-describedby"] == f"{name}-intro"
        note = page.by_id[f"{name}-intro"]
        assert note["tag"] == "p"
        assert {"setting-description", "prompt-fold-intro"} <= set(
            note["attrs"]["class"].split()
        )
        assert note["attrs"]["data-i18n"] == FOLDS[name][1]

    @pytest.mark.parametrize("name", FOLDS)
    def test_the_add_button_never_submits_and_has_its_key(
        self, name: str, page: Page
    ) -> None:
        button = page.by_id[f"{name}-add"]
        assert button["tag"] == "button"
        assert button["attrs"]["type"] == "button"
        assert "prompt-add-btn" in button["attrs"]["class"].split()
        assert "btn" in button["attrs"]["class"].split()
        labelled = [
            node
            for node in page.i18n_nodes
            if _inside(node, f"{name}-add")
            and node["attrs"].get("data-i18n") == ADD_KEYS[name]
        ]
        assert labelled

    @pytest.mark.parametrize("name", FOLDS)
    def test_the_count_is_a_status_and_the_badge_is_hidden_until_there_is_a_row(
        self, name: str, page: Page
    ) -> None:
        count = page.by_id[f"{name}-count"]
        assert count["attrs"]["role"] == "status"
        assert count["attrs"]["class"] == "prompt-count"
        badge = page.by_id[f"{name}-badge"]
        assert "hidden" in badge["attrs"]
        assert badge["attrs"]["class"] == "prompt-fold-badge"
        assert badge["ancestors"][-1]["tag"] == "summary"

    @pytest.mark.parametrize("name", FOLDS)
    def test_the_empty_note_says_the_default_and_is_a_description(
        self, name: str, page: Page
    ) -> None:
        note = page.by_id[f"{name}-empty"]
        assert note["attrs"]["data-i18n"] == EMPTY_KEYS[name]
        assert {"setting-description", "prompt-empty"} <= set(
            note["attrs"]["class"].split()
        )

    def test_the_mode_select_offers_the_two_modes_of_the_server(
        self, page: Page
    ) -> None:
        select = page.by_id["feedback-resubmit-mode"]
        assert select["tag"] == "select"
        assert "setting-select" in select["attrs"]["class"].split()
        assert select["attrs"]["aria-describedby"] == "feedback-resubmit-mode-hint"
        options = [
            node["attrs"]["value"]
            for node in page.i18n_nodes
            if node["tag"] == "option" and _inside(node, "feedback-resubmit-mode")
        ]
        assert options == list(prompt_switching.RESUBMIT_MODES)
        assert page.by_id["feedback-resubmit-mode"]["ancestors"][-1]["tag"] == "label"
        hint = page.by_id["feedback-resubmit-mode-hint"]
        assert hint["attrs"]["data-i18n"] == "settings.resubmitModeHint"
        assert _inside(select, "resubmit-followups-fold")

    def test_the_ids_are_unique(self) -> None:
        text = TEMPLATE.read_text(encoding="utf-8")
        for name in FOLDS:
            for suffix in ("fold", "list", "add", "count", "badge", "empty", "intro"):
                assert text.count(f'id="{name}-{suffix}"') == 1, (name, suffix)
        assert text.count('id="feedback-resubmit-mode"') == 1
        assert text.count('id="feedback-resubmit-mode-hint"') == 1

    def test_every_element_the_script_looks_up_is_in_the_page(self) -> None:
        script = SETTINGS_JS.read_text(encoding="utf-8")
        text = TEMPLATE.read_text(encoding="utf-8")
        wanted = set(
            re.findall(r'"((?:resubmit-followups|suffix-presets)-[a-z]+)"', script)
        )
        wanted |= {"feedback-resubmit-mode"}
        assert wanted, "the script names the elements it uses"
        for element_id in wanted:
            assert f'id="{element_id}"' in text, element_id

    def test_the_maxlength_of_the_prompt_boxes_next_to_the_folds_is_unchanged(
        self, page: Page
    ) -> None:
        for element_id in ("feedback-resubmit-prompt", "feedback-prompt-suffix"):
            assert page.by_id[element_id]["attrs"]["maxlength"] == str(
                prompt_switching.PROMPT_TEXT_MAX_LENGTH
            )


class TestTheTexts:
    def _keys(self, page: Page) -> list[tuple[str, str, dict[str, Any]]]:
        found = []
        for node in page.i18n_nodes:
            inside = any(
                _inside(node, f"{name}-fold")
                or node["attrs"].get("id") == f"{name}-fold"
                for name in FOLDS
            )
            if not inside:
                continue
            for name, value in node["attrs"].items():
                if name.startswith("data-i18n"):
                    found.append((name, value, node))
        return found

    SCRIPT_KEYS = (
        "settings.followupRound",
        "settings.followupMoveUp",
        "settings.followupMoveDown",
        "settings.followupRemove",
        "settings.followupPlaceholder",
        "settings.presetLine",
        "settings.presetMoveUp",
        "settings.presetMoveDown",
        "settings.presetRemove",
        "settings.presetPhase",
        "settings.presetLabel",
        "settings.presetSuffix",
        "settings.presetPhasePlaceholder",
        "settings.presetLabelPlaceholder",
        "settings.presetSuffixPlaceholder",
        "settings.promptListCount",
    )

    @pytest.mark.parametrize("locale", LOCALES_LIST)
    def test_every_key_of_the_folds_and_of_the_script_is_in_every_locale(
        self, locale: str, page: Page
    ) -> None:
        tree = _locale(locale)
        keys = {value for _, value, _ in self._keys(page)} | set(self.SCRIPT_KEYS)
        keys |= {"settings.resubmitMode", "settings.resubmitModeHint"}
        assert len(keys) >= 20
        missing = [
            key
            for key in sorted(keys)
            if not isinstance(_lookup(tree, key), str) or not _lookup(tree, key)
        ]
        assert not missing

    def test_the_script_writes_every_key_it_uses_out_in_full(self) -> None:
        script = SETTINGS_JS.read_text(encoding="utf-8")
        for key in self.SCRIPT_KEYS:
            assert f't("{key}"' in script, key

    @pytest.mark.parametrize("locale", LOCALES_LIST)
    def test_the_placeholders_are_the_ones_the_script_passes(self, locale: str) -> None:
        tree = _locale(locale)
        for key in (
            "followupRound",
            "followupMoveUp",
            "followupMoveDown",
            "followupRemove",
            "presetLine",
            "presetMoveUp",
            "presetMoveDown",
            "presetRemove",
        ):
            text = tree["settings"][key]
            assert re.findall(r"\{\{(\w+)\}\}", text) == ["number"], (locale, key)
            assert "{" not in text.replace("{{number}}", ""), (locale, key)
        count = tree["settings"]["promptListCount"]
        assert sorted(re.findall(r"\{\{(\w+)\}\}", count)) == ["count", "max"]
        assert "{" not in count.replace("{{count}}", "").replace("{{max}}", "")

    def test_the_fallback_text_of_the_page_reads_like_the_english_locale(
        self, page: Page
    ) -> None:
        english = _locale("en")
        wrong = []
        for name, key, node in self._keys(page):
            written = _lookup(english, key)
            if name == "data-i18n" and _words(node["text"]) != _words(written):
                wrong.append((key, _words(node["text"])[:50]))
        assert not wrong

    @pytest.mark.parametrize("locale", LOCALES_LIST)
    def test_the_reset_confirmation_names_the_two_new_settings(
        self, locale: str
    ) -> None:
        text = _locale(locale)["settings"]["resetFeedbackConfirm"]
        english = ("follow-up", "suffix lines")
        chinese_cn = ("后续提示语", "按任务类型换的后缀")
        chinese_tw = ("後續提示語", "依任務類型換的後綴")
        words = {"en": english, "zh-CN": chinese_cn, "zh-TW": chinese_tw}[locale]
        for word in words:
            assert word in text, (locale, word)

    def test_the_script_confirmation_reads_like_the_english_locale(self) -> None:
        script = SETTINGS_JS.read_text(encoding="utf-8")
        english = _locale("en")["settings"]["resetFeedbackConfirm"]
        assert json.dumps(english, ensure_ascii=False)[1:-1] in script

    def test_the_notes_say_the_numbers_of_the_server(self) -> None:
        english = _locale("en")["settings"]
        assert "round 1" in english["followupsIntro"]
        assert "Round 2" in english["followupsIntro"]
        for locale in LOCALES_LIST:
            tree = _locale(locale)["settings"]
            assert tree["followupsIntro"] and tree["presetsIntro"]

    @pytest.mark.parametrize("locale", LOCALES_LIST)
    def test_the_count_says_how_many_rows_before_how_many_are_allowed(
        self, locale: str
    ) -> None:
        count = _locale(locale)["settings"]["promptListCount"]
        assert count.index("{{count}}") < count.index("{{max}}")

    @pytest.mark.parametrize("locale", LOCALES_LIST)
    def test_the_two_modes_read_differently_in_every_locale(self, locale: str) -> None:
        settings = _locale(locale)["settings"]
        assert settings["resubmitModeEscalate"] != settings["resubmitModeRotate"]

    def test_the_pseudo_locale_has_the_new_keys_too(self) -> None:
        pseudo = _locale("_pseudo/pseudo")
        for key in self.SCRIPT_KEYS:
            assert isinstance(_lookup(pseudo, key), str), key

    @pytest.mark.parametrize(
        ("doc", "locale", "mention"),
        [
            (CONFIGURATION_DOCS[0], "en", "a fold named “{name}”"),
            (CONFIGURATION_DOCS[1], "zh-CN", "名为“{name}”的折叠区"),
        ],
        ids=["english", "chinese"],
    )
    @pytest.mark.parametrize("summary", ["followupsSummary", "presetsSummary"])
    def test_the_configuration_pages_name_the_folds_the_way_the_page_does(
        self, doc: Path, locale: str, mention: str, summary: str
    ) -> None:
        name = _locale(locale)["settings"][summary]
        sentence = mention.format(name=name)
        assert sentence in doc.read_text(encoding="utf-8"), (
            f"{doc.name} lacks {sentence!r}"
        )

    @pytest.mark.parametrize(
        ("doc", "marker"),
        [
            (CONFIGURATION_DOCS[0], "**Editing in the page.**"),
            (CONFIGURATION_DOCS[1], "**在页面里编辑。**"),
        ],
        ids=["english", "chinese"],
    )
    def test_the_configuration_pages_say_that_a_value_that_cannot_be_read_is_a_400(
        self, doc: Path, marker: str
    ) -> None:
        text = doc.read_text(encoding="utf-8")
        start = text.index(marker)
        bullet = text[start : text.index("\n", start)]
        assert "POST /api/update-feedback-config" in bullet
        assert "`400 invalid_value`" in bullet
        assert "500" not in bullet


def _declared(rule: str) -> dict[str, str]:
    """The ``property: value`` pairs of one rule body."""
    return {
        name.strip(): value.strip()
        for name, value in re.findall(r"([a-z-]+)\s*:\s*([^;]+);", rule)
    }


def _colour(value: str) -> tuple[int, int, int, float]:
    """``#rrggbb`` or ``rgb[a](r, g, b[, a])`` as red, green, blue, alpha."""
    value = value.strip()
    found = re.fullmatch(r"#([0-9a-fA-F]{6})", value)
    if found:
        number = int(found.group(1), 16)
        return (number >> 16 & 255, number >> 8 & 255, number & 255, 1.0)
    found = re.fullmatch(
        r"rgba?\(\s*(\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?\s*\)", value
    )
    assert found, f"not a colour: {value!r}"
    alpha = float(found.group(4)) if found.group(4) else 1.0
    return (int(found.group(1)), int(found.group(2)), int(found.group(3)), alpha)


class TestTheStyle:
    css = MAIN_CSS.read_text(encoding="utf-8")

    def _rule(self, selector: str) -> str:
        match = re.search(re.escape(selector) + r"\s*\{([^}]*)\}", self.css)
        assert match, selector
        return match.group(1)

    def test_the_summary_is_a_touch_target(self) -> None:
        rule = self._rule(".prompt-fold-summary")
        assert re.search(r"min-height:\s*2\.75rem", rule), "44 px at the base size"
        assert "cursor: pointer" in rule
        assert "list-style: none" in rule

    def test_the_browser_markers_are_taken_off_and_one_arrow_is_drawn(self) -> None:
        assert "display: none" in self._rule(
            ".prompt-fold-summary::-webkit-details-marker"
        )
        assert "transform: rotate(-45deg)" in self._rule(".prompt-fold-summary::before")
        assert "transform: rotate(45deg)" in self._rule(
            ".prompt-fold[open] > .prompt-fold-summary::before"
        )
        assert re.search(
            r"transition:\s*transform", self._rule(".prompt-fold-summary::before")
        )

    def test_a_hidden_badge_stays_hidden(self) -> None:
        assert "display: none" in self._rule(".prompt-fold-badge[hidden]")

    def test_a_note_in_a_fold_starts_at_the_left_edge(self) -> None:
        assert "margin-left: 0" in self._rule(".prompt-fold .setting-description")

    def test_an_empty_list_takes_no_room(self) -> None:
        assert "display: none" in self._rule(".prompt-list:empty")

    def test_the_list_is_a_column_without_bullets(self) -> None:
        rule = self._rule(".prompt-list")
        assert "list-style: none" in rule and "flex-direction: column" in rule

    def test_the_row_buttons_are_touch_targets_on_a_touch_screen(self) -> None:
        coarse = re.search(
            r"@media \(pointer: coarse\)\s*\{\s*\.prompt-row-btn\s*\{([^}]*)\}",
            self.css,
        )
        assert coarse
        assert "width: 2.75rem" in coarse.group(1)
        assert "height: 2.75rem" in coarse.group(1)
        base = self._rule(".prompt-row-btn")
        assert re.search(r"width:\s*2\.25rem", base)
        assert re.search(r"height:\s*2\.25rem", base)

    def test_a_button_at_the_end_of_the_list_looks_off_and_does_not_light_up(
        self,
    ) -> None:
        assert "opacity: 0.35" in self._rule('.prompt-row-btn[aria-disabled="true"]')
        assert "cursor: not-allowed" in self._rule(
            '.prompt-row-btn[aria-disabled="true"]'
        )
        # every rule that lights a button up leaves out the buttons that are off, in both themes
        sheet = re.sub(r"/\*.*?\*/", "", self.css, flags=re.DOTALL)
        hovers = [
            selector.strip()
            for prelude in re.findall(r"([^{};]+)\{", sheet)
            for selector in prelude.split(",")
            if ".prompt-row-btn" in selector and ":hover" in selector
        ]
        assert len(hovers) == 4, hovers
        for selector in hovers:
            assert ':not([aria-disabled="true"])' in selector, selector

    def test_a_focused_button_has_a_visible_ring(self) -> None:
        rule = self._rule(".prompt-row-btn:focus-visible")
        assert "outline: 2px solid" in rule
        assert "outline-offset" in rule

    def test_the_remove_button_turns_red_on_hover(self) -> None:
        rule = self._rule(
            '.prompt-row-btn[data-action="remove"]:hover:not([aria-disabled="true"])'
        )
        assert "var(--error-300)" in rule

    def test_the_icon_does_not_take_the_click(self) -> None:
        assert "pointer-events: none" in self._rule(".prompt-row-icon")

    def test_the_add_button_beats_the_global_button_rules(self) -> None:
        # the global ``.btn`` (min-width 130px, a large padding) comes later in the file: a rule
        # with one class would lose to it, so this one names the button with three
        rule = self._rule(".prompt-list-footer .prompt-add-btn.btn")
        assert "min-width: 0" in rule
        assert "width: auto" in rule
        assert re.search(r"min-height:\s*2\.75rem", rule)
        assert self.css.index(
            ".prompt-list-footer .prompt-add-btn.btn"
        ) < self.css.index("\n.btn {")

    def test_the_two_boxes_of_a_line_stand_in_one_column_on_a_phone(self) -> None:
        assert re.search(
            r"@media \(max-width: 520px\)\s*\{\s*\.prompt-preset-conditions\s*\{\s*grid-template-columns: minmax\(0, 1fr\);",
            self.css,
        )
        assert "repeat(2, minmax(0, 1fr))" in self._rule(".prompt-preset-conditions")

    def test_a_phone_gets_less_padding(self) -> None:
        mobile = re.search(
            r"\.bark-options-body \{\s*padding: 0 0\.75rem 0\.25rem;\s*\}\s*\.prompt-fold-summary \{\s*padding: 0\.5rem 0\.75rem;\s*\}\s*\.prompt-fold-body \{\s*padding: 0 0\.75rem 0\.25rem;\s*\}\s*\.prompt-row \{\s*padding: 0\.5rem;\s*\}",
            self.css,
        )
        assert mobile

    def test_a_text_box_in_a_row_has_no_extra_margin_and_grows_downwards_only(
        self,
    ) -> None:
        assert "margin-top: 0" in self._rule(".prompt-row .setting-input")
        assert "resize: vertical" in self._rule(".prompt-row textarea.setting-input")

    def test_the_light_theme_has_its_own_colours(self) -> None:
        for selector in (
            '[data-theme="light"] .prompt-fold',
            '[data-theme="light"] .prompt-fold-summary',
            '[data-theme="light"] .prompt-fold-badge',
            '[data-theme="light"] .prompt-row',
            '[data-theme="light"] .prompt-row-title',
            '[data-theme="light"] .prompt-row-btn',
            '[data-theme="light"] .prompt-row-btn:hover:not([aria-disabled="true"])',
            '[data-theme="light"] .prompt-row-btn[data-action="remove"]:hover:not([aria-disabled="true"])',
        ):
            rule = self._rule(selector)
            assert re.search(r"(?:color|background|border-color):", rule), selector
        assert re.search(
            r'\[data-theme="light"\] \.prompt-field-title,\s*\[data-theme="light"\] \.prompt-count\s*\{[^}]*color:',
            self.css,
        )

    def test_the_light_theme_draws_dark_ink_and_veils_on_the_light_page(self) -> None:
        # The dark theme writes light ink on a dark page; the light theme has to write the same roles
        # the other way round, or a text is light on light (a mistake no test of "has a colour" sees).
        def dark(selector: str, *properties: str) -> None:
            declared = _declared(self._rule(selector))
            for name in properties:
                red, green, blue, _ = _colour(declared[name])
                assert max(red, green, blue) < 100, (selector, name, declared[name])

        def pale(selector: str, name: str) -> None:
            red, green, blue, _ = _colour(_declared(self._rule(selector))[name])
            assert min(red, green, blue) > 200, (selector, name)

        light = '[data-theme="light"] '
        hover = ':hover:not([aria-disabled="true"])'
        dark(f"{light}.prompt-fold", "border-color")
        pale(f"{light}.prompt-fold", "background")
        dark(f"{light}.prompt-fold-summary", "color")
        dark(f"{light}.prompt-fold-badge", "color")
        dark(f"{light}.prompt-row", "border-color", "background")
        dark(f"{light}.prompt-row-title", "color")
        dark(f"{light}.prompt-row-btn", "border-color", "background", "color")
        dark(f"{light}.prompt-row-btn{hover}", "border-color", "background", "color")
        grouped = re.search(
            r'\[data-theme="light"\] \.prompt-field-title,\s*\[data-theme="light"\] \.prompt-count\s*\{([^}]*)\}',
            self.css,
        )
        assert grouped
        red, green, blue, _ = _colour(_declared(grouped.group(1))["color"])
        assert max(red, green, blue) < 100

        remove = _declared(
            self._rule(f'{light}.prompt-row-btn[data-action="remove"]{hover}')
        )
        red, green, blue, _ = _colour(remove["border-color"])
        assert red > green and red > blue, "a red border"
        # the red of the light page is the deep one; ``--error-300`` is the pale red of the dark page
        assert remove["color"] == "var(--error-500)"

    def test_every_class_the_script_and_the_page_use_has_a_rule(self) -> None:
        script = SETTINGS_JS.read_text(encoding="utf-8")
        template = TEMPLATE.read_text(encoding="utf-8")
        classes = set(re.findall(r'"(prompt-[a-z-]+)"', script))
        classes |= set(re.findall(r'className = "(prompt-[a-z-]+)"', script))
        classes |= set(re.findall(r"\b(prompt-[a-z-]+)\b", template))
        classes -= {"prompt-suffix"}
        assert classes >= {
            "prompt-row",
            "prompt-row-head",
            "prompt-row-title",
            "prompt-row-actions",
            "prompt-row-btn",
            "prompt-row-boxes",
            "prompt-field",
            "prompt-field-title",
            "prompt-preset-conditions",
            "prompt-fold",
            "prompt-fold-summary",
            "prompt-fold-badge",
            "prompt-fold-body",
            "prompt-fold-intro",
            "prompt-list",
            "prompt-list-footer",
            "prompt-add-btn",
            "prompt-count",
            "prompt-empty",
        }
        for name in sorted(classes):
            assert re.search(rf"\.{re.escape(name)}\b", self.css), name

    def test_the_bark_rules_that_the_tests_of_r1097_read_are_still_there(self) -> None:
        for selector in (
            ".bark-options",
            ".bark-options-summary",
            ".bark-option-group",
        ):
            assert self._rule(selector)
