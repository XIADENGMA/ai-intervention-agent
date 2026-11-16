"""R1095: the options of a Bark push: level, volume, sound, call, group, archive, ttl, subtitle, image, markdown.

(R1096 added an eleventh key to the same registry, ``bark_retract``. It is not a parameter of the push, so
what it does is pinned in ``test_bark_retract_r1096.py``; here it only has to be one of the keys.)

A push could carry a title, a body, an icon, a click link and a text to copy. The other things Bark
can do with a push (how urgent it is, which sound it plays, which group it joins, how long Bark keeps
it, a picture, the whole prompt instead of its first 100 characters) could only be asked for by the
*code*, through the metadata of an event, and no event ever asked. A user who wanted the push to ring in
silent mode had no way to say so.

Ten settings of ``[notification]`` now say it (the registry holds one more since R1096). ``bark_options`` holds their ranges and the one place that
writes them into the request. What the code stands on was read in the sources of Bark, not only in its
documentation (the app's ``NotificationServiceExtension``, and ``route_push.go`` and ``apns/apns.go`` of
bark-server):

* bark-server turns every parameter other than ``title`` / ``subtitle`` / ``body`` / ``sound`` into a
  *string* (``fmt.Sprintf("%v", v)``) and writes its name in lower case. The app reads ``level``,
  ``volume``, ``call`` and ``isArchive`` as strings and compares them with ``"1"``: a boolean
  ``isArchive`` arrives as ``"true"`` and is not ``"1"``. So these four are sent as strings and ``ttl``
  as a number;
* ``ttl`` of ``0`` or less makes the app not save the push at all, so ``0`` means "leave it out";
* ``volume`` counts only for ``level = "critical"``;
* a non-empty ``markdown`` replaces the body in the notification. The whole push has to fit in the 4096
  bytes of APNs, and **nothing in bark-server checks that**: a push that is one byte too large is
  refused by APNs and bark-server answers 500, so the user gets no notification at all;
* bark-server builds the APNs payload with Go's ``json.Marshal``, which writes ``<``, ``>`` and ``&``
  as ``\\u003c`` (6 bytes) and U+2028 / U+2029 as ``\\u2028``, and it puts ``group`` in the payload twice
  (as the thread id and as a field). A prompt with ``->``, ``&&`` or ``List<str>`` in it is common; one
  character in ten of those adds 1.5 KB to 3 KB of text.

``go_json`` and ``apns_payload_size`` below are a model of what bark-server builds, written from those
two files and independent of ``bark_options`` (which counts the same bytes its own way). The size tests
use the model as the judge.

What this file pins:

* A. each setting is read the same way every time: the tables of values for the nine normalisers, the
  fixed point at the default, and idempotence;
* B. a value a REST caller sends and Bark cannot use (``critial``, ``true`` for a level, a list for a
  volume) is named as unusable, so the routes answer 400; the same value in ``config.toml`` falls
  back to the default (R791: one typo must not take the section down);
* C. what the provider sends: nothing at all for the defaults (the request is byte for byte what it was
  before), exactly one parameter per setting, with the wire type Bark reads, ``volume`` only when the
  final level is ``critical``, and the metadata of an event winning over the settings;
* D. the size of the push, judged by the model of bark-server, for hostile prompts and the longest
  values of every other setting; ``markdown`` never takes the place of a summary it cannot hold;
* E. the settings in the model, the section, the file and the manager: defaults, normalisation on
  assignment, a typo in the file, and a round trip through the file;
* F. the two routes: ``update-notification-config`` applies and persists them (400 for a value that
  cannot be used, nothing changed), ``test-bark`` sends them;
* G. the keys are the same list in the template, the section model, the manager model and the
  OpenAPI document, and every one of them changes the push (none is dead);
* H. the path the MCP server takes: ``_dispatch_new_task_notification`` puts the full prompt in the
  event only when ``bark_markdown`` is on, and the push a real manager and provider send fits.

Pattern: B (a setting must reach the wire the way the other side reads it).
"""

from __future__ import annotations

import json
import threading
import tomllib
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any, ClassVar
from unittest.mock import MagicMock, patch

import pytest
from flask.testing import FlaskClient

import ai_intervention_agent.server_feedback as server
from ai_intervention_agent import bark_options
from ai_intervention_agent.bark_options import (
    BARK_ARCHIVE_MODES,
    BARK_FULL_MESSAGE_KEY,
    BARK_FULL_MESSAGE_MAX,
    BARK_IMAGE_MAX,
    BARK_LEVELS,
    BARK_LINE_MAX,
    BARK_OPTION_DEFAULTS,
    BARK_OPTION_NORMALIZERS,
    BARK_PAYLOAD_BUDGET,
    BARK_TTL_MAX,
    BARK_VOLUME_DEFAULT,
    BARK_VOLUME_MAX,
    BARK_VOLUME_MIN,
    as_flag,
    camel_case_name,
    fit_to_bytes,
    normalize_bark_image,
    normalize_bark_is_archive,
    normalize_bark_level,
    normalize_bark_line,
    normalize_bark_sound,
    normalize_bark_ttl,
    normalize_bark_volume,
    payload_options,
    unusable_option_fields,
)
from ai_intervention_agent.config_manager import ConfigManager
from ai_intervention_agent.notification_manager import (
    NotificationConfig,
    NotificationManager,
)
from ai_intervention_agent.notification_models import (
    NotificationEvent,
    NotificationTrigger,
    NotificationType,
)
from ai_intervention_agent.notification_providers import BarkNotificationProvider
from ai_intervention_agent.server_config import WebUIConfig
from ai_intervention_agent.shared_types import SECTION_MODELS
from ai_intervention_agent.web_ui import WebFeedbackUI
from tests.test_bark_click_url_mcp_path_r778 import _pushed, _real_manager

REPO = Path(__file__).resolve().parent.parent
LOOPBACK = {"REMOTE_ADDR": "127.0.0.1"}
APNS_LIMIT = 4096
INF = float("inf")
NAN = float("nan")

ROUTES = "ai_intervention_agent.web_ui_routes.notification"
NOTIFICATION_MANAGER = "ai_intervention_agent.notification_manager"


# --------------------------------------------------------------------------------------------------
# A model of what bark-server sends to APNs
# --------------------------------------------------------------------------------------------------
# What ``route_push.go`` reads into the message itself; every other parameter is an extra one.
# ``id`` is both: ``msg.Id = val`` (the collapse id) and ``msg.ExtParams["id"] = val``, so it is
# not in this set and the model counts it as an extra (R1096 sends one).
MESSAGE_FIELDS = {"device_key", "subtitle", "title", "body", "sound"}


def go_json(value: Any) -> str:
    """Go's ``json.Marshal``: Python's compact JSON, and ``<`` ``>`` ``&`` U+2028 U+2029 as ``\\uXXXX``."""
    text = json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    for char in "<>&\u2028\u2029":
        text = text.replace(char, f"\\u{ord(char):04x}")
    return text


def apns_payload_size(request: dict[str, Any]) -> int:
    """The bytes of the payload bark-server sends to APNs for ``request`` (``apns.Push``).

    Every field of the alert is counted in full even when empty (Go leaves some out), and the
    extras are strings under lower-case names, so the size is an upper bound, never a lower one.
    """
    sound = request.get("sound", "1107")
    if "sound" in request and not sound.endswith(".caf"):
        sound += ".caf"
    aps: dict[str, Any] = {
        "alert": {
            "title": request.get("title", ""),
            "subtitle": request.get("subtitle", ""),
            "body": request.get("body", ""),
        },
        "category": "myNotificationCategory",
        "mutable-content": 1,
        "sound": sound,
    }
    if "group" in request:
        aps["thread-id"] = request["group"]
    extras = {
        key.lower(): str(value)
        for key, value in request.items()
        if key not in MESSAGE_FIELDS
    }
    return len(go_json({"aps": aps, **extras}).encode("utf-8"))


def utf8(text: str) -> int:
    return len(text.encode("utf-8"))


def budget_size(request: dict[str, Any]) -> int:
    """What ``BARK_PAYLOAD_BUDGET`` counts: the request as Go writes it, and ``group`` a second time.

    The second copy is the thread id of the alert. This is the module's own rule written again
    from the model above, so that the budget is checked against something the module did not compute.
    """
    group = request.get("group")
    twice = utf8(go_json(group)) if isinstance(group, str) else 0
    return utf8(go_json(request)) + twice


# --------------------------------------------------------------------------------------------------
# A provider whose HTTP client records the request
# --------------------------------------------------------------------------------------------------
class Answer:
    status_code = 200
    text = ""

    def json(self) -> dict[str, int]:
        return {"code": 200}


class Session:
    def __init__(self) -> None:
        self.bodies: list[dict[str, Any]] = []

    def post(self, url: str, **kwargs: Any) -> Answer:
        self.bodies.append(kwargs["json"])
        return Answer()

    def close(self) -> None:
        return None


class Config:
    """The configuration object a provider sees; an option exists only when the test gives it."""

    def __init__(self, **settings: Any) -> None:
        self.bark_enabled = True
        self.bark_url = "http://h.test/push"
        self.bark_device_key = "KEY"
        self.bark_icon = ""
        self.bark_action = "none"
        self.bark_url_template = ""
        for name, value in settings.items():
            setattr(self, name, value)


def push(
    settings: dict[str, Any] | None = None,
    *,
    metadata: dict[str, Any] | None = None,
    message: str = "Message",
    title: str = "Title",
) -> dict[str, Any]:
    """The JSON body the provider posts for one event."""
    provider = BarkNotificationProvider(Config(**(settings or {})))
    provider.session.close()  # the real client is never used
    session = Session()
    provider.session = session
    event = NotificationEvent.model_construct(
        id="ev1",
        title=title,
        message=message,
        trigger=NotificationTrigger.IMMEDIATE,
        types=[NotificationType.BARK],
        metadata={"task_id": "t1"} if metadata is None else metadata,
    )
    try:
        assert provider.send(event) is True
    finally:
        provider.close()
    assert len(session.bodies) == 1
    return session.bodies[0]


BASE_FIELDS = {"title", "body", "device_key"}


def extras(body: dict[str, Any]) -> dict[str, Any]:
    """What the body carries beyond the three fields every push has."""
    return {key: value for key, value in body.items() if key not in BASE_FIELDS}


# --------------------------------------------------------------------------------------------------
# A. The normalisers
# --------------------------------------------------------------------------------------------------
LEVELS = [
    ("default", "default"),
    ("active", "active"),
    ("timeSensitive", "timeSensitive"),
    ("passive", "passive"),
    ("critical", "critical"),
    ("TIMESENSITIVE", "timeSensitive"),
    ("  Critical ", "critical"),
    ("", "default"),
    ("   ", "default"),
    ("loud", "default"),
    ("critial", "default"),
    (3, "default"),
    (True, "default"),
    (None, "default"),
    (["critical"], "default"),
]
ARCHIVES = [
    ("default", "default"),
    ("always", "always"),
    ("never", "never"),
    ("ALWAYS", "always"),
    (True, "always"),
    (False, "never"),
    ("1", "always"),
    ("0", "never"),
    ("yes", "always"),
    ("off", "never"),
    (1, "always"),
    (0, "never"),
    ("", "default"),
    ("maybe", "default"),
    (2, "default"),
    (None, "default"),
    ([], "default"),
]
VOLUMES = [
    (0, 0),
    (5, 5),
    (7, 7),
    (10, 10),
    ("7", 7),
    (" 7 ", 7),
    (7.9, 7),
    ("1e1", 10),
    (-3, 0),
    ("-1", 0),
    (11, 10),
    (99, 10),
    (True, 5),
    (False, 5),
    (None, 5),
    ("loud", 5),
    ("", 5),
    ([7], 5),
    (INF, 5),
    (-INF, 5),
    (NAN, 5),
    (10**400, 5),
]
TTLS = [
    (0, 0),
    (1, 1),
    (3600, 3600),
    ("3600", 3600),
    (BARK_TTL_MAX, BARK_TTL_MAX),
    (BARK_TTL_MAX + 1, BARK_TTL_MAX),
    (10**12, BARK_TTL_MAX),
    (-5, 0),
    (0.5, 0),
    (True, 0),
    (None, 0),
    ("x", 0),
    (INF, 0),
    (NAN, 0),
    ([5], 0),
    (10**400, 0),
]
LINES = [
    ("aiia", "aiia"),
    ("  a   b\n c ", "a b c"),
    ("a\x00b", "ab"),
    ("x" * 150, "x" * 100),
    ("x" * 99 + " y", "x" * 99),
    ("你好", "你好"),
    (5, "5"),
    (None, ""),
    (True, ""),
    (["a"], ""),
]
SOUNDS = [
    ("minuet", "minuet"),
    ("minuet.caf", "minuet.caf"),
    (" bell ", "bell"),
    ("a-b_c.d", "a-b_c.d"),
    ("x" * 64, "x" * 64),
    ("x" * 65, ""),
    ("-bad", ""),
    (".bad", ""),
    ("a b", ""),
    ("a/b", ""),
    ("", ""),
    (None, ""),
]
IMAGES = [
    ("https://img.test/a.png", "https://img.test/a.png"),
    ("http://img.test/a.png", "http://img.test/a.png"),
    ("HTTPS://IMG.TEST/A.PNG", "HTTPS://IMG.TEST/A.PNG"),
    (" https://img.test/a.png ", "https://img.test/a.png"),
    ("https://" + "a" * 2040, "https://" + "a" * 2040),
    ("https://" + "a" * 2041, ""),
    ("ftp://img.test/a.png", ""),
    ("img.test/a.png", ""),
    ("https://img.test/a b.png", ""),
    ("", ""),
    (None, ""),
    (5, ""),
]
FLAGS = [
    (True, True),
    (False, False),
    (1, True),
    (0, False),
    (2.5, True),
    (NAN, False),
    ("1", True),
    ("true", True),
    ("YES", True),
    (" on ", True),
    ("0", False),
    ("off", False),
    ("", False),
    ("garbage", False),
    (None, False),
    ([], False),
    ({}, False),
]

TABLES = {
    "bark_level": (normalize_bark_level, LEVELS),
    "bark_is_archive": (normalize_bark_is_archive, ARCHIVES),
    "bark_volume": (normalize_bark_volume, VOLUMES),
    "bark_ttl": (normalize_bark_ttl, TTLS),
    "bark_group": (normalize_bark_line, LINES),
    "bark_subtitle": (normalize_bark_line, LINES),
    "bark_sound": (normalize_bark_sound, SOUNDS),
    "bark_image": (normalize_bark_image, IMAGES),
    "bark_call": (as_flag, FLAGS),
    "bark_markdown": (as_flag, FLAGS),
    "bark_retract": (as_flag, FLAGS),
}
CASES = [
    pytest.param(key, value, expected, id=f"{key}-{value!r:.30}")
    for key, (_normalize, rows) in TABLES.items()
    for value, expected in rows
]


class TestEachSettingIsReadTheSameWayEveryTime:
    @pytest.mark.parametrize(("key", "value", "expected"), CASES)
    def test_the_table(self, key: str, value: Any, expected: Any) -> None:
        normalize = TABLES[key][0]
        result = normalize(value)
        assert result == expected
        assert type(result) is type(expected)

    def test_the_tables_cover_every_setting(self) -> None:
        assert set(TABLES) == set(BARK_OPTION_DEFAULTS) == set(BARK_OPTION_NORMALIZERS)

    @pytest.mark.parametrize("key", sorted(TABLES))
    def test_the_registered_normaliser_is_the_one_the_table_tests(
        self, key: str
    ) -> None:
        assert BARK_OPTION_NORMALIZERS[key] is TABLES[key][0]

    @pytest.mark.parametrize("key", sorted(TABLES))
    def test_the_default_is_a_fixed_point_of_its_normaliser(self, key: str) -> None:
        default = BARK_OPTION_DEFAULTS[key]
        result = BARK_OPTION_NORMALIZERS[key](default)
        assert result == default
        assert type(result) is type(default)

    @pytest.mark.parametrize(("key", "value", "expected"), CASES)
    def test_normalising_twice_changes_nothing(
        self, key: str, value: Any, expected: Any
    ) -> None:
        normalize = TABLES[key][0]
        assert normalize(expected) == expected

    def test_the_levels_and_archive_modes_are_what_bark_knows(self) -> None:
        """Bark's levels are these five (``default`` is "send none"); ``isArchive`` is ``1`` or ``0``."""
        assert BARK_LEVELS == (
            "default",
            "active",
            "timeSensitive",
            "passive",
            "critical",
        )
        assert BARK_ARCHIVE_MODES == ("default", "always", "never")


# --------------------------------------------------------------------------------------------------
# B. What a REST caller may send
# --------------------------------------------------------------------------------------------------
UNUSABLE = [
    {"bark_level": 3},
    {"bark_level": True},
    {"bark_level": ["critical"]},
    {"bark_level": "critial"},
    {"bark_is_archive": "maybe"},
    {"bark_is_archive": []},
    {"bark_is_archive": 2},
    {"bark_sound": "a b"},
    {"bark_sound": 5},
    {"bark_sound": "x" * 65},
    {"bark_image": "ftp://img.test/a.png"},
    {"bark_image": 5},
    {"bark_image": "https://a b"},
    {"bark_group": 5},
    {"bark_group": ["a"]},
    {"bark_subtitle": True},
    {"bark_volume": True},
    {"bark_volume": "loud"},
    {"bark_volume": [7]},
    {"bark_volume": INF},
    {"bark_ttl": {}},
    {"bark_ttl": "x"},
    {"bark_ttl": NAN},
    {"bark_call": []},
    {"bark_call": {}},
    {"bark_markdown": ["yes"]},
    {"bark_retract": []},
]
USABLE = [
    {},
    {"bark_level": None},
    {"bark_level": ""},
    {"bark_level": " TimeSensitive "},
    {"bark_is_archive": True},
    {"bark_is_archive": 1},
    {"bark_is_archive": "NEVER"},
    {"bark_sound": ""},
    {"bark_sound": "minuet.caf"},
    {"bark_image": ""},
    {"bark_image": "https://a.test/b.png"},
    {"bark_group": ""},
    {"bark_group": "x" * 500},
    {"bark_subtitle": "  "},
    {"bark_volume": 7},
    {"bark_volume": "7"},
    {"bark_volume": 7.5},
    {"bark_volume": 99},
    {"bark_ttl": 0},
    {"bark_ttl": -1},
    {"bark_ttl": "3600"},
    {"bark_call": "yes"},
    {"bark_call": 0},
    {"bark_call": False},
    {"bark_markdown": 1},
    {"bark_retract": 1},
]


class TestAValueBarkCannotUseIsNamed:
    @pytest.mark.parametrize("values", UNUSABLE, ids=repr)
    def test_it_is_listed(self, values: dict[str, Any]) -> None:
        assert unusable_option_fields(values) == list(values)

    @pytest.mark.parametrize("values", USABLE, ids=repr)
    def test_a_value_that_can_be_read_is_not(self, values: dict[str, Any]) -> None:
        assert unusable_option_fields(values) == []

    def test_the_defaults_are_usable(self) -> None:
        assert unusable_option_fields(BARK_OPTION_DEFAULTS) == []

    def test_every_setting_has_a_value_that_is_unusable(self) -> None:
        """A setting that accepted anything would let a typo through as a silent success."""
        assert {name for values in UNUSABLE for name in values} == set(
            BARK_OPTION_DEFAULTS
        )

    def test_each_name_is_listed_once_in_the_order_given(self) -> None:
        values = {"bark_volume": [1], "bark_level": "ok?", "bark_call": "yes"}
        assert unusable_option_fields(values) == ["bark_volume", "bark_level"]

    def test_a_name_that_is_no_option_is_left_to_the_caller(self) -> None:
        assert unusable_option_fields({"bark_url": 5, "enabled": []}) == []

    @pytest.mark.parametrize(
        ("key", "value"),
        [
            (key, value)
            for key in ("bark_level", "bark_is_archive", "bark_sound", "bark_image")
            for value, _ in TABLES[key][1]
        ],
        ids=repr,
    )
    def test_what_the_file_would_turn_into_the_default_the_routes_refuse(
        self, key: str, value: Any
    ) -> None:
        """One rule decides both: a value is refused exactly when reading it gives up and takes the default.

        (A blank or the default itself is not giving up.)
        """
        normalized = BARK_OPTION_NORMALIZERS[key](value)
        gave_up = (
            normalized == BARK_OPTION_DEFAULTS[key]
            and isinstance(value, str)
            and value.strip().lower() not in {"", BARK_OPTION_DEFAULTS[key].lower()}
        )
        if isinstance(value, str):
            assert (key in unusable_option_fields({key: value})) == gave_up


# --------------------------------------------------------------------------------------------------
# C. What the provider sends
# --------------------------------------------------------------------------------------------------
class TestThePushCarriesTheSettings:
    def test_the_defaults_send_the_request_this_module_did_not_exist_for(self) -> None:
        body = push()
        assert (
            json.dumps(body, separators=(",", ":"))
            == '{"title":"Title","body":"Message","device_key":"KEY"}'
        )

    def test_a_config_without_the_options_is_the_defaults(self) -> None:
        """A duck-typed configuration (older tests, a test route) has no such attributes."""
        assert push(dict(BARK_OPTION_DEFAULTS)) == push()

    def test_unreadable_values_in_the_config_are_the_defaults_not_a_failure(
        self,
    ) -> None:
        settings = {
            "bark_level": 7,
            "bark_volume": "loud",
            "bark_sound": "a b",
            "bark_call": "maybe",
            "bark_group": ["a"],
            "bark_is_archive": "perhaps",
            "bark_ttl": [1],
            "bark_subtitle": None,
            "bark_image": "ftp://x.test/a.png",
            "bark_markdown": [],
        }
        assert push(settings) == push()

    @pytest.mark.parametrize(
        ("settings", "expected"),
        [
            ({"bark_level": "active"}, {"level": "active"}),
            ({"bark_level": "timeSensitive"}, {"level": "timeSensitive"}),
            ({"bark_level": "passive"}, {"level": "passive"}),
            ({"bark_level": "critical"}, {"level": "critical", "volume": "5"}),
            (
                {"bark_level": "critical", "bark_volume": 9},
                {"level": "critical", "volume": "9"},
            ),
            (
                {"bark_level": "critical", "bark_volume": 0},
                {"level": "critical", "volume": "0"},
            ),
            ({"bark_volume": 9}, {}),
            ({"bark_level": "passive", "bark_volume": 9}, {"level": "passive"}),
            ({"bark_sound": "minuet"}, {"sound": "minuet"}),
            ({"bark_call": True}, {"call": "1"}),
            ({"bark_group": "aiia"}, {"group": "aiia"}),
            ({"bark_is_archive": "always"}, {"isArchive": "1"}),
            ({"bark_is_archive": "never"}, {"isArchive": "0"}),
            ({"bark_ttl": 3600}, {"ttl": 3600}),
            ({"bark_subtitle": "under the title"}, {"subtitle": "under the title"}),
            (
                {"bark_image": "https://img.test/a.png"},
                {"image": "https://img.test/a.png"},
            ),
        ],
        ids=lambda value: json.dumps(value) if isinstance(value, dict) else repr(value),
    )
    def test_a_setting_adds_exactly_its_own_parameter(
        self, settings: dict[str, Any], expected: dict[str, Any]
    ) -> None:
        body = push(settings)
        assert extras(body) == expected
        assert {key: body[key] for key in BASE_FIELDS} == {
            "title": "Title",
            "body": "Message",
            "device_key": "KEY",
        }

    def test_a_setting_at_its_default_adds_nothing(self) -> None:
        for key, default in BARK_OPTION_DEFAULTS.items():
            assert extras(push({key: default})) == {}, key

    def test_the_wire_types_are_the_ones_bark_reads(self) -> None:
        body = push(
            {
                "bark_level": "critical",
                "bark_volume": 7,
                "bark_call": True,
                "bark_is_archive": "never",
                "bark_ttl": 60,
            }
        )
        for name in ("level", "volume", "call", "isArchive"):
            assert type(body[name]) is str, name
        assert type(body["ttl"]) is int
        assert body["volume"] == "7"

    def test_every_setting_at_once_sends_each_parameter_once(self) -> None:
        body = push(
            {
                "bark_level": "critical",
                "bark_volume": 8,
                "bark_sound": "minuet",
                "bark_call": True,
                "bark_group": "aiia",
                "bark_is_archive": "always",
                "bark_ttl": 86400,
                "bark_subtitle": "sub",
                "bark_image": "https://img.test/a.png",
                "bark_markdown": True,
            },
            message="short",
        )
        assert set(extras(body)) == {
            "level",
            "volume",
            "sound",
            "call",
            "group",
            "isArchive",
            "ttl",
            "subtitle",
            "image",
            "markdown",
        }
        assert body["markdown"] == "short"


class TestTheEventMayStillAskForItself:
    """The metadata of an event is applied after the settings, one parameter at a time."""

    def test_the_event_group_beats_the_setting(self) -> None:
        body = push(
            {"bark_group": "from-config"},
            metadata={"task_id": "t", "group": "from-event"},
        )
        assert body["group"] == "from-event"

    def test_the_event_sound_beats_the_setting(self) -> None:
        body = push({"bark_sound": "minuet"}, metadata={"sound": "bell"})
        assert body["sound"] == "bell"

    def test_the_event_archive_beats_the_setting(self) -> None:
        body = push({"bark_is_archive": "always"}, metadata={"isArchive": "0"})
        assert body["isArchive"] == "0"

    def test_a_setting_the_event_does_not_ask_for_stays(self) -> None:
        body = push(
            {"bark_group": "aiia", "bark_sound": "minuet"}, metadata={"sound": "bell"}
        )
        assert (body["group"], body["sound"]) == ("aiia", "bell")

    def test_an_event_that_raises_the_level_brings_the_volume(self) -> None:
        body = push(
            {"bark_level": "active", "bark_volume": 9}, metadata={"level": "critical"}
        )
        assert (body["level"], body["volume"]) == ("critical", "9")

    def test_an_event_that_lowers_the_level_takes_the_volume_away(self) -> None:
        body = push(
            {"bark_level": "critical", "bark_volume": 9}, metadata={"level": "passive"}
        )
        assert body["level"] == "passive"
        assert "volume" not in body

    def test_an_event_that_asks_for_critical_with_default_settings_gets_the_default_volume(
        self,
    ) -> None:
        body = push(metadata={"level": "critical"})
        assert (body["level"], body["volume"]) == ("critical", "5")

    def test_a_level_in_another_spelling_is_not_critical_to_bark(self) -> None:
        """Bark compares the level as it is written; ``Critical`` is an unknown level there."""
        body = push({"bark_volume": 9}, metadata={"level": "Critical"})
        assert "volume" not in body

    def test_the_names_the_event_may_not_set_stay_the_providers(self) -> None:
        body = push(
            {"bark_group": "aiia"},
            metadata={"title": "x", "body": "x", "device_key": "x", "ttl": 5},
        )
        assert (body["title"], body["body"], body["device_key"]) == (
            "Title",
            "Message",
            "KEY",
        )
        assert "ttl" not in body


# --------------------------------------------------------------------------------------------------
# D. The size of the push
# --------------------------------------------------------------------------------------------------
HOSTILE_PROMPTS = {
    "plain words": "word " * 4000,
    "html characters": "<>&" * 4000,
    "arrows and ands": "a -> b && c " * 1500,
    "generics": "fn f() -> Result<Vec<String>, Box<dyn Error>> {}\n" * 300,
    "chinese": "请确认是否可以删除迁移文件？" * 1000,
    "emoji": "😀" * 6000,
    "newlines": "line\n" * 4000,
    "quotes": '"' * 6000,
    "line separators": "x\u2028" * 4000,
    "paragraph separators": "x\u2029" * 4000,
    "control characters": "\x01" * 6000,
}

# The longest value every other setting takes (an image address of 600 characters is long already).
LONGEST_OTHERS: dict[str, Any] = {
    "bark_level": "critical",
    "bark_volume": 10,
    "bark_sound": "x" * 64,
    "bark_call": True,
    "bark_group": "你" * 100,
    "bark_is_archive": "always",
    "bark_ttl": BARK_TTL_MAX,
    "bark_subtitle": "好" * 100,
    "bark_image": "https://img.test/" + "a" * 583,
}


def summary_of(prompt: str) -> str:
    """The body the MCP server makes of a prompt (``_dispatch_new_task_notification``)."""
    return prompt[:100] + ("..." if len(prompt) > 100 else "")


def push_with_markdown(
    prompt: str, settings: dict[str, Any] | None = None, **kwargs: Any
) -> dict[str, Any]:
    return push(
        {"bark_markdown": True, **(settings or {})},
        metadata={
            "task_id": "t1",
            BARK_FULL_MESSAGE_KEY: prompt[:BARK_FULL_MESSAGE_MAX],
        },
        message=summary_of(prompt),
        **kwargs,
    )


class TestThePushFitsWhatAppleAccepts:
    @pytest.mark.parametrize("name", sorted(HOSTILE_PROMPTS))
    def test_a_hostile_prompt_alone(self, name: str) -> None:
        body = push_with_markdown(HOSTILE_PROMPTS[name])
        assert apns_payload_size(body) <= APNS_LIMIT
        assert "markdown" in body

    @pytest.mark.parametrize("name", sorted(HOSTILE_PROMPTS))
    def test_a_hostile_prompt_with_the_longest_other_settings(self, name: str) -> None:
        prompt = HOSTILE_PROMPTS[name]
        body = push_with_markdown(prompt, LONGEST_OTHERS)
        assert apns_payload_size(body) <= APNS_LIMIT

    def test_the_budget_leaves_room_below_the_limit(self) -> None:
        """The model's ``aps`` shell is what the budget leaves out; it has to fit in what is left."""
        worst = max(
            apns_payload_size(push_with_markdown(prompt, LONGEST_OTHERS))
            for prompt in HOSTILE_PROMPTS.values()
        )
        assert worst <= BARK_PAYLOAD_BUDGET + 200
        assert BARK_PAYLOAD_BUDGET + 200 < APNS_LIMIT

    @pytest.mark.parametrize(
        "others", [None, LONGEST_OTHERS], ids=["alone", "longest others"]
    )
    @pytest.mark.parametrize("name", sorted(HOSTILE_PROMPTS))
    def test_the_payload_fills_the_budget_and_not_a_byte_more(
        self, name: str, others: dict[str, Any] | None
    ) -> None:
        """Every prompt here is longer than the room, so the cut alone decides the size.

        The upper bound is the budget the module states; the lower bound says the cut keeps all it
        can (the next character, six bytes at most, would not have fitted, and a space may be
        dropped with it). Both are measured with the model's own count, not the module's.
        """
        size = budget_size(push_with_markdown(HOSTILE_PROMPTS[name], others))
        assert BARK_PAYLOAD_BUDGET - 16 < size <= BARK_PAYLOAD_BUDGET

    @staticmethod
    def sent_and_room(extra: dict[str, Any], image_length: int) -> tuple[bool, int]:
        """Whether the markdown is sent for a prompt of ``<`` and the room the model leaves for it.

        ``<`` costs six bytes, so the summary (100 characters and ``...``) is 603 bytes long and
        the room can be brought below it with an image address, a subtitle and a group. The room is
        the budget less the push without markdown and less the ``,"markdown":""`` around it.
        """
        prompt = "<" * 5000
        settings = {
            **extra,
            "bark_image": "https://i.test/" + "a" * (image_length - 15),
        }
        arguments: dict[str, Any] = {
            "metadata": {
                "task_id": "t1",
                BARK_FULL_MESSAGE_KEY: prompt[:BARK_FULL_MESSAGE_MAX],
            },
            "message": summary_of(prompt),
        }
        without = push(settings, **arguments)
        with_markdown = push({**settings, "bark_markdown": True}, **arguments)
        room = BARK_PAYLOAD_BUDGET - budget_size(without) - utf8(',"markdown":""')
        return "markdown" in with_markdown, room

    SUMMARY_BYTES = 603  # 100 * 6 + len("...")
    CROWDED: ClassVar[dict[str, dict[str, Any]]] = {
        "subtitle": {"bark_subtitle": "<" * 100},
        "subtitle and group": {"bark_subtitle": "<" * 100, "bark_group": "<" * 100},
    }

    @pytest.mark.parametrize("crowd", sorted(CROWDED))
    def test_the_markdown_is_sent_exactly_when_the_summary_fits_in_what_is_left(
        self, crowd: str
    ) -> None:
        """One comparison decides, and it is the same comparison for every size of the rest.

        Sent with less room than the summary, the markdown would show less than the notification
        shows without it. The sweep moves the room across that point (the image address grows
        from 15 to 2048 characters) and the model says on which side each length is.
        """
        extra = self.CROWDED[crowd]
        wrong: list[tuple[int, int, bool]] = []
        sent_count = 0
        lengths = range(15, 2049, 25)
        for length in lengths:
            sent, room = self.sent_and_room(extra, length)
            if sent != (room >= self.SUMMARY_BYTES):
                wrong.append((length, room, sent))
            sent_count += sent
        assert not wrong, wrong[:5]
        assert 0 < sent_count < len(lengths), "the sweep must cross the point"

    @pytest.mark.parametrize("crowd", sorted(CROWDED))
    def test_the_point_itself_and_the_byte_on_each_side_of_it(self, crowd: str) -> None:
        """Room equal to the summary is enough; one byte less is not; one byte more is."""
        extra = self.CROWDED[crowd]
        _, room = self.sent_and_room(extra, 15)
        # Each ASCII character added to the address takes one byte of the room.
        at_point = 15 + room - self.SUMMARY_BYTES
        assert 15 < at_point < 2048, at_point
        for length, expected_room, expected_sent in (
            (at_point - 1, self.SUMMARY_BYTES + 1, True),
            (at_point, self.SUMMARY_BYTES, True),
            (at_point + 1, self.SUMMARY_BYTES - 1, False),
        ):
            assert self.sent_and_room(extra, length) == (expected_sent, expected_room)

    @pytest.mark.parametrize("name", sorted(HOSTILE_PROMPTS))
    def test_the_markdown_is_the_start_of_the_prompt(self, name: str) -> None:
        prompt = HOSTILE_PROMPTS[name]
        markdown = push_with_markdown(prompt)["markdown"]
        kept = markdown[:-1] if markdown.endswith("…") else markdown
        assert prompt.strip().startswith(kept)
        assert markdown == prompt.strip() or markdown.endswith("…")

    def test_a_character_that_go_writes_in_six_bytes_costs_six(self) -> None:
        """The same number of characters: ``<`` leaves less room than ``a`` because of Go's escape."""
        plain = push_with_markdown("a" * 6000)["markdown"]
        html = push_with_markdown("<" * 6000)["markdown"]
        assert len(html) < len(plain)
        assert len(html) * 6 <= len(plain) + 6

    def test_a_group_counts_twice(self) -> None:
        """The thread id and the field of the same name are both in the payload."""
        without = push_with_markdown("x" * 6000)
        with_group = push_with_markdown("x" * 6000, {"bark_group": "<" * 100})
        assert apns_payload_size(with_group) <= APNS_LIMIT
        assert len(with_group["markdown"]) < len(without["markdown"])
        # 100 characters of 6 bytes, twice, plus the key
        assert len(without["markdown"]) - len(with_group["markdown"]) >= 1200

    def test_nothing_is_sent_when_there_is_no_room_for_it(self) -> None:
        body = push_with_markdown(
            "x" * 6000,
            {
                "bark_image": "https://img.test/" + "a" * 2000,
                "bark_subtitle": "<" * 100,
                "bark_group": "<" * 100,
            },
        )
        assert "markdown" not in body
        assert body["image"].endswith("a" * 2000)
        assert body["body"] == summary_of("x" * 6000)

    @pytest.mark.parametrize("image_length", range(0, 2049, 64))
    def test_a_markdown_that_cannot_hold_the_summary_is_not_sent(
        self, image_length: int
    ) -> None:
        """The room shrinks as the image address grows; the rule holds at every point of it."""
        prompt = HOSTILE_PROMPTS["chinese"]
        settings = {"bark_image": "https://i.test/" + "a" * max(image_length - 15, 0)}
        body = push_with_markdown(prompt, settings)
        if "markdown" in body:
            assert utf8(body["markdown"]) >= utf8(body["body"])
            assert apns_payload_size(body) <= APNS_LIMIT

    def test_a_lone_surrogate_does_not_reach_the_wire(self) -> None:
        """The prompt is cleaned where it enters (R845); the markdown does not rely on that."""
        body = push(
            {"bark_markdown": True},
            metadata={"task_id": "t", BARK_FULL_MESSAGE_KEY: "ab\ud800cd" + "x" * 5000},
        )
        json.dumps(body, ensure_ascii=False).encode(
            "utf-8"
        )  # raises on a lone surrogate
        assert body["markdown"].startswith("ab\ufffdcd")

    def test_a_whole_prompt_that_fits_is_sent_whole(self) -> None:
        prompt = "# Title\n\nPlease **review** `a < b && c > d`.\n"
        body = push_with_markdown(prompt)
        assert body["markdown"] == prompt.strip()
        assert body["body"] == prompt.strip()

    def test_the_cut_never_splits_a_character(self) -> None:
        for prompt in ("你" * 6000, "😀" * 6000, "é" * 6000):
            text = push_with_markdown(prompt)["markdown"]
            assert text.endswith("…")
            text.encode("utf-8")
            assert set(text[:-1]) == {prompt[0]}


class TestFitToBytes:
    def test_text_that_fits_comes_back_unchanged(self) -> None:
        assert fit_to_bytes("hello", 100) == "hello"

    def test_the_limit_is_in_bytes_of_the_encoded_json_string(self) -> None:
        assert fit_to_bytes("a" * 10, 10) == "a" * 10
        cut = fit_to_bytes("a" * 11, 10)
        assert cut == "a" * 7 + "…"  # the ellipsis is 3 bytes
        assert utf8(cut) == 10

    def test_a_limit_of_zero_or_less_keeps_nothing(self) -> None:
        assert fit_to_bytes("abc", 0) == ""
        assert fit_to_bytes("abc", -5) == ""

    def test_the_result_never_costs_more_than_the_limit_as_go_writes_it(self) -> None:
        text = '<>&\n"\\你😀\u2028\u2029x' * 500
        for limit in (1, 2, 3, 5, 7, 11, 50, 333, 1000):
            cut = fit_to_bytes(text, limit)
            assert utf8(go_json(cut)) - 2 <= limit, limit

    def test_the_longest_cut_is_taken(self) -> None:
        """One more character than the cut keeps would not fit."""
        text = "ab<c" * 200
        for limit in (10, 40, 123, 500):
            kept = fit_to_bytes(text, limit)[:-1]
            assert text.startswith(kept)
            assert utf8(go_json(text[: len(kept) + 1] + "…")) - 2 > limit, limit


# --------------------------------------------------------------------------------------------------
# E. The settings in the model, the section, the file and the manager
# --------------------------------------------------------------------------------------------------
class TestTheModels:
    def test_the_manager_model_starts_at_the_defaults(self) -> None:
        config = NotificationConfig()
        for key, default in BARK_OPTION_DEFAULTS.items():
            assert getattr(config, key) == default, key
            assert type(getattr(config, key)) is type(default), key

    def test_an_unreadable_value_in_the_constructor_is_the_default(self) -> None:
        config = NotificationConfig(bark_level="loud", bark_volume="x", bark_call=[])  # ty: ignore[invalid-argument-type]
        assert (config.bark_level, config.bark_volume, config.bark_call) == (
            "default",
            5,
            False,
        )

    @pytest.mark.parametrize(
        ("key", "value", "expected"),
        [
            ("bark_level", "TIMESENSITIVE", "timeSensitive"),
            ("bark_volume", "7", 7),
            ("bark_volume", 99, 10),
            ("bark_call", "yes", True),
            ("bark_is_archive", True, "always"),
            ("bark_ttl", "-4", 0),
            ("bark_group", "a\nb", "a b"),
            ("bark_image", "ftp://x", ""),
        ],
    )
    def test_assignment_normalises(self, key: str, value: Any, expected: Any) -> None:
        config = NotificationConfig()
        setattr(config, key, value)
        assert getattr(config, key) == expected

    def test_the_section_model_has_the_same_defaults(self) -> None:
        section = SECTION_MODELS["notification"]().model_dump()
        for key, default in BARK_OPTION_DEFAULTS.items():
            assert section[key] == default, key
            assert type(section[key]) is type(default), key

    RAW_VALUES: ClassVar[dict[str, Any]] = {
        "bark_level": "TIMESENSITIVE",
        "bark_volume": "99",
        "bark_sound": "  minuet  ",
        "bark_call": 2.5,  # a flag for as_flag, a validation error for a plain bool
        "bark_group": "a\n" + "b" * 200,
        "bark_is_archive": True,
        "bark_ttl": "-4",
        "bark_subtitle": "x\x07" + "y" * 200,
        "bark_image": "  https://img.test/a.png  ",
        "bark_markdown": 5,
        "bark_retract": 3,
    }

    @pytest.mark.parametrize("key", sorted(BARK_OPTION_NORMALIZERS))
    def test_the_section_model_reads_every_key_as_its_normaliser_does(
        self, key: str
    ) -> None:
        """The section is what ``config.toml`` is read through; a key it does not clean is raw there."""
        raw = self.RAW_VALUES[key]
        expected = BARK_OPTION_NORMALIZERS[key](raw)
        assert expected != raw, "the value must be one that the normaliser changes"
        assert (
            SECTION_MODELS["notification"](**{key: raw}).model_dump()[key] == expected
        )

    def test_the_raw_values_name_every_key(self) -> None:
        assert set(self.RAW_VALUES) == set(BARK_OPTION_NORMALIZERS)

    def test_the_section_reads_each_key_on_its_own(self) -> None:
        """R791: one unreadable value must not hand back the raw section for the rest."""
        result = ConfigManager._validate_section(
            "notification",
            {
                "bark_level": "loud",
                "bark_volume": "abc",
                "bark_sound": "a b",
                "bark_call": "maybe",
                "bark_ttl": -5,
                "bark_image": "ftp://x",
                "bark_is_archive": "perhaps",
                "bark_group": "kept",
                "bark_markdown": "yes",
                "sound_volume": 250,
            },
        )
        assert result["bark_level"] == "default"
        assert result["bark_volume"] == 5
        assert result["bark_sound"] == ""
        assert result["bark_call"] is False
        assert result["bark_ttl"] == 0
        assert result["bark_image"] == ""
        assert result["bark_is_archive"] == "default"
        assert result["bark_group"] == "kept"
        assert result["bark_markdown"] is True
        assert result["sound_volume"] == 100


class World:
    """A config file, a real ``ConfigManager`` on it (no watcher, no timer), and a manager that uses it."""

    def __init__(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch, text: str
    ) -> None:
        self.path = tmp_path / "config.toml"
        self.path.write_text(text, encoding="utf-8")
        self.config = ConfigManager(str(self.path))
        monkeypatch.setattr(self.config, "_save_config", lambda: None)
        monkeypatch.setattr(f"{NOTIFICATION_MANAGER}.get_config", lambda: self.config)
        monkeypatch.setattr(f"{NOTIFICATION_MANAGER}.CONFIG_FILE_AVAILABLE", True)
        self.manager = NotificationManager._create_test_instance()


def world(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, body: str) -> World:
    return World(tmp_path, monkeypatch, "[notification]\n" + body)


EVERY_OPTION_IN_THE_FILE = """\
bark_level = "critical"
bark_volume = 8
bark_sound = "minuet"
bark_call = true
bark_group = "aiia"
bark_is_archive = "never"
bark_ttl = 3600
bark_subtitle = "sub"
bark_image = "https://img.test/a.png"
bark_markdown = true
bark_retract = true
"""
EVERY_OPTION_VALUE = {
    "bark_level": "critical",
    "bark_volume": 8,
    "bark_sound": "minuet",
    "bark_call": True,
    "bark_group": "aiia",
    "bark_is_archive": "never",
    "bark_ttl": 3600,
    "bark_subtitle": "sub",
    "bark_image": "https://img.test/a.png",
    "bark_markdown": True,
    "bark_retract": True,
}


class TestTheFile:
    def test_the_manager_reads_every_option_from_the_file(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        w = world(tmp_path, monkeypatch, EVERY_OPTION_IN_THE_FILE)
        w.manager.refresh_config_from_file(force=True)
        for key, value in EVERY_OPTION_VALUE.items():
            assert getattr(w.manager.config, key) == value, key

    def test_a_file_without_the_options_gives_the_defaults(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        w = world(tmp_path, monkeypatch, 'bark_url = "https://h.test/push"\n')
        w.manager.refresh_config_from_file(force=True)
        for key, default in BARK_OPTION_DEFAULTS.items():
            assert getattr(w.manager.config, key) == default, key

    def test_a_typo_in_the_file_costs_that_one_option_only(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        w = world(
            tmp_path,
            monkeypatch,
            'bark_level = "critial"\nbark_volume = "abc"\nbark_group = "kept"\n'
            'bark_image = "ftp://x"\nbark_ttl = 90\n',
        )
        w.manager.refresh_config_from_file(force=True)
        config = w.manager.config
        assert (config.bark_level, config.bark_volume) == ("default", 5)
        assert config.bark_image == ""
        assert (config.bark_group, config.bark_ttl) == ("kept", 90)

    def test_the_manager_builds_its_config_from_the_file(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        world(tmp_path, monkeypatch, EVERY_OPTION_IN_THE_FILE)
        config = NotificationConfig.from_config_file()
        for key, value in EVERY_OPTION_VALUE.items():
            assert getattr(config, key) == value, key

    def test_a_change_goes_to_the_section_and_back_through_the_file(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        w = world(tmp_path, monkeypatch, "enabled = true\n")
        w.manager.update_config(
            bark_level="timeSensitive",
            bark_volume=3,
            bark_call=True,
            bark_ttl=600,
            bark_is_archive="always",
            bark_group="g",
            bark_markdown=True,
        )
        section = w.config.get_section("notification")
        assert section["bark_level"] == "timeSensitive"
        assert section["bark_volume"] == 3
        assert section["bark_call"] is True
        assert section["bark_ttl"] == 600
        assert section["bark_is_archive"] == "always"

        w.config._save_config_immediate()
        written = tomllib.loads(w.path.read_text(encoding="utf-8"))["notification"]
        assert written["bark_level"] == "timeSensitive"
        assert written["bark_call"] is True
        assert written["bark_ttl"] == 600
        assert type(written["bark_ttl"]) is int
        assert written["bark_markdown"] is True

        reread = ConfigManager(str(w.path)).get_section("notification")
        for key in (
            "bark_level",
            "bark_volume",
            "bark_call",
            "bark_ttl",
            "bark_is_archive",
            "bark_group",
            "bark_markdown",
        ):
            assert reread[key] == section[key], key

    def test_a_saved_default_is_written_as_the_default(
        self, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        w = world(tmp_path, monkeypatch, "enabled = true\n")
        w.manager.update_config(bark_group="g")
        section = w.config.get_section("notification")
        for key, default in BARK_OPTION_DEFAULTS.items():
            if key != "bark_group":
                assert section[key] == default, key


# --------------------------------------------------------------------------------------------------
# F. The routes
# --------------------------------------------------------------------------------------------------
@pytest.fixture(scope="module")
def client() -> Iterator[FlaskClient]:
    with pytest.MonkeyPatch.context() as patcher:
        patcher.setenv("AI_AGENT_ENABLE_SWAGGER", "1")
        ui = WebFeedbackUI(prompt="", auto_resubmit_timeout=0, port=19795)
    ui.app.config["TESTING"] = True
    ui.limiter.enabled = False
    yield ui.app.test_client()


def manager() -> NotificationManager:
    """A manager that is not the process singleton."""
    mgr = object.__new__(NotificationManager)
    mgr.config = NotificationConfig()
    mgr._config_lock = threading.RLock()
    return mgr


@contextmanager
def route_with(mgr: NotificationManager) -> Iterator[MagicMock]:
    """Run the route against ``mgr`` with a config manager that records what is persisted."""
    with (
        patch.multiple(ROUTES, notification_manager=mgr, NOTIFICATION_AVAILABLE=True),
        patch(f"{ROUTES}.get_config") as get_config,
    ):
        get_config.return_value.get_section.return_value = {}
        yield get_config.return_value


PAGE_REQUEST = {
    "barkLevel": "timeSensitive",
    "barkVolume": 9,
    "barkSound": "minuet",
    "barkCall": True,
    "barkGroup": "aiia",
    "barkIsArchive": "always",
    "barkTtl": 3600,
    "barkSubtitle": "sub",
    "barkImage": "https://img.test/a.png",
    "barkMarkdown": True,
    "barkRetract": True,
}


class TestTheUpdateRoute:
    def test_the_page_spelling_sets_every_option(self, client: FlaskClient) -> None:
        mgr = manager()
        with route_with(mgr) as config_mgr:
            response = client.post("/api/update-notification-config", json=PAGE_REQUEST)

        assert response.status_code == 200, response.get_data(as_text=True)
        expected = {
            "bark_level": "timeSensitive",
            "bark_volume": 9,
            "bark_sound": "minuet",
            "bark_call": True,
            "bark_group": "aiia",
            "bark_is_archive": "always",
            "bark_ttl": 3600,
            "bark_subtitle": "sub",
            "bark_image": "https://img.test/a.png",
            "bark_markdown": True,
            "bark_retract": True,
        }
        for key, value in expected.items():
            assert getattr(mgr.config, key) == value, key
        persisted = config_mgr.update_section.call_args.args[1]
        assert {key: persisted[key] for key in expected} == expected

    def test_the_page_names_are_the_camel_case_of_the_keys(self) -> None:
        assert {camel_case_name(key) for key in BARK_OPTION_DEFAULTS} == set(
            PAGE_REQUEST
        )

    def test_the_snake_case_spelling_works_too(self, client: FlaskClient) -> None:
        mgr = manager()
        with route_with(mgr):
            response = client.post(
                "/api/update-notification-config",
                json={"bark_level": "passive", "bark_ttl": 5, "bark_markdown": True},
            )
        assert response.status_code == 200
        assert (mgr.config.bark_level, mgr.config.bark_ttl) == ("passive", 5)
        assert mgr.config.bark_markdown is True

    def test_a_request_that_names_one_option_leaves_the_others_alone(
        self, client: FlaskClient
    ) -> None:
        mgr = manager()
        mgr.config.bark_group = "kept"
        mgr.config.bark_volume = 2
        with route_with(mgr) as config_mgr:
            response = client.post(
                "/api/update-notification-config", json={"barkLevel": "passive"}
            )
        assert response.status_code == 200
        assert (mgr.config.bark_group, mgr.config.bark_volume) == ("kept", 2)
        assert mgr.config.bark_level == "passive"
        assert set(config_mgr.update_section.call_args.args[1]) == {"bark_level"}

    def test_values_are_normalised_on_the_way_in(self, client: FlaskClient) -> None:
        mgr = manager()
        with route_with(mgr) as config_mgr:
            response = client.post(
                "/api/update-notification-config",
                json={
                    "barkLevel": "TIMESENSITIVE",
                    "barkVolume": "7",
                    "barkTtl": "3600",
                    "barkIsArchive": True,
                    "barkGroup": "a\nb",
                    "barkCall": "yes",
                },
            )
        assert response.status_code == 200
        persisted = config_mgr.update_section.call_args.args[1]
        assert persisted == {
            "bark_level": "timeSensitive",
            "bark_volume": 7,
            "bark_ttl": 3600,
            "bark_is_archive": "always",
            "bark_group": "a b",
            "bark_call": True,
        }
        assert mgr.config.bark_level == "timeSensitive"

    @pytest.mark.parametrize(
        ("request_key", "field", "bad"),
        [
            ("barkLevel", "bark_level", "critial"),
            ("barkLevel", "bark_level", 3),
            ("barkLevel", "bark_level", True),
            ("barkVolume", "bark_volume", "loud"),
            ("barkVolume", "bark_volume", [7]),
            ("barkVolume", "bark_volume", True),
            ("barkSound", "bark_sound", "a b"),
            ("barkCall", "bark_call", []),
            ("barkGroup", "bark_group", ["a"]),
            ("barkIsArchive", "bark_is_archive", "maybe"),
            ("barkTtl", "bark_ttl", {}),
            ("barkSubtitle", "bark_subtitle", 5),
            ("barkImage", "bark_image", "ftp://img.test/a.png"),
            ("barkMarkdown", "bark_markdown", ["yes"]),
            ("bark_level", "bark_level", "critial"),
        ],
        ids=lambda value: repr(value),
    )
    def test_a_value_that_cannot_be_used_is_a_400_that_names_the_field(
        self, client: FlaskClient, request_key: str, field: str, bad: Any
    ) -> None:
        mgr = manager()
        before = mgr.config.model_dump()
        # a usable value for another option rides along: the 400 must change none of it
        body = {"webIcon": "changed.png", "barkGroup": "also", request_key: bad}
        with route_with(mgr) as config_mgr:
            response = client.post("/api/update-notification-config", json=body)
        assert response.status_code == 400, response.get_data(as_text=True)
        payload = response.get_json()
        assert payload["status"] == "error"
        assert payload["error"] == "invalid_value"
        assert payload["fields"] == [field]
        assert mgr.config.model_dump() == before
        config_mgr.update_section.assert_not_called()

    def test_several_bad_values_are_all_named(self, client: FlaskClient) -> None:
        with route_with(manager()):
            response = client.post(
                "/api/update-notification-config",
                json={"barkLevel": "loud", "barkVolume": [1], "barkCall": "yes"},
            )
        assert response.status_code == 400
        assert response.get_json()["fields"] == ["bark_level", "bark_volume"]

    def test_the_value_is_not_echoed(self, client: FlaskClient) -> None:
        with route_with(manager()):
            response = client.post(
                "/api/update-notification-config",
                json={"barkImage": "ftp://secret.example/token-123"},
            )
        assert response.status_code == 400
        assert "token-123" not in response.get_data(as_text=True)

    def test_null_puts_an_option_back_to_its_default(self, client: FlaskClient) -> None:
        """Not a 400: ``null`` clears a text setting of this route, and for these it is the default."""
        mgr = manager()
        mgr.config.bark_group = "was"
        mgr.config.bark_level = "passive"
        mgr.config.bark_volume = 2
        with route_with(mgr):
            response = client.post(
                "/api/update-notification-config",
                json={"barkLevel": None, "barkGroup": None, "barkVolume": None},
            )
        assert response.status_code == 200
        assert (mgr.config.bark_group, mgr.config.bark_level) == ("", "default")
        assert mgr.config.bark_volume == BARK_OPTION_DEFAULTS["bark_volume"]


class FakeProvider:
    """Stands in for the provider of the test route: keeps the configuration it was built with."""

    configs: ClassVar[list[Any]] = []
    events: ClassVar[list[Any]] = []
    succeed: ClassVar[bool] = True

    def __init__(self, config: Any) -> None:
        self.configs.append(config)

    def send(self, event: Any) -> bool:
        self.events.append(event)
        return self.succeed

    def close(self) -> None:
        return None


@contextmanager
def route_with_fake_provider() -> Iterator[type[FakeProvider]]:
    FakeProvider.configs, FakeProvider.events, FakeProvider.succeed = [], [], True
    with patch.multiple(
        ROUTES,
        notification_manager=MagicMock(),
        NOTIFICATION_AVAILABLE=True,
        BarkNotificationProvider=FakeProvider,
    ):
        yield FakeProvider


TEST_REQUEST = {
    "bark_device_key": "K",
    "bark_level": "timeSensitive",
    "bark_volume": 9,
    "bark_sound": "minuet",
    "bark_call": True,
    "bark_group": "aiia",
    "bark_is_archive": "never",
    "bark_ttl": 90,
    "bark_subtitle": "sub",
    "bark_image": "https://img.test/a.png",
    "bark_markdown": True,
}


class TestTheTestRoute:
    def test_the_options_in_the_request_reach_the_push(
        self, client: FlaskClient
    ) -> None:
        with route_with_fake_provider() as provider:
            response = client.post("/api/test-bark", json=TEST_REQUEST)
        assert response.status_code == 200, response.get_data(as_text=True)
        config = provider.configs[0]
        assert config.bark_level == "timeSensitive"
        assert config.bark_volume == 9
        assert config.bark_sound == "minuet"
        assert config.bark_call is True
        assert config.bark_group == "aiia"
        assert config.bark_is_archive == "never"
        assert config.bark_ttl == 90
        assert config.bark_subtitle == "sub"
        assert config.bark_image == "https://img.test/a.png"
        assert config.bark_markdown is True

    def test_a_request_without_options_tests_with_the_defaults(
        self, client: FlaskClient
    ) -> None:
        with route_with_fake_provider() as provider:
            response = client.post("/api/test-bark", json={"bark_device_key": "K"})
        assert response.status_code == 200
        config = provider.configs[0]
        for key, default in BARK_OPTION_DEFAULTS.items():
            assert getattr(config, key) == default, key

    def test_the_values_are_normalised_like_the_settings_are(
        self, client: FlaskClient
    ) -> None:
        with route_with_fake_provider() as provider:
            client.post(
                "/api/test-bark",
                json={
                    "bark_device_key": "K",
                    "bark_volume": "99",
                    "bark_level": " PASSIVE ",
                },
            )
        config = provider.configs[0]
        assert (config.bark_volume, config.bark_level) == (10, "passive")

    @pytest.mark.parametrize("field", sorted(BARK_OPTION_DEFAULTS))
    def test_a_value_that_cannot_be_used_is_a_400_and_nothing_is_sent(
        self, client: FlaskClient, field: str
    ) -> None:
        bad = next(values[field] for values in UNUSABLE if field in values)
        with route_with_fake_provider() as provider:
            response = client.post(
                "/api/test-bark", json={"bark_device_key": "K", field: bad}
            )
        assert response.status_code == 400
        payload = response.get_json()
        assert payload["error"] == "invalid_value"
        assert payload["fields"] == [field]
        assert provider.configs == []

    def test_the_test_event_goes_through_the_real_provider_to_the_wire(
        self, client: FlaskClient
    ) -> None:
        """The route's own configuration object is read by the real provider the way a manager's is."""
        sessions: list[Session] = []
        original = BarkNotificationProvider.__init__

        def init(self: BarkNotificationProvider, config: Any) -> None:
            original(self, config)
            self.session.close()
            sessions.append(Session())
            self.session = sessions[-1]

        with (
            patch.multiple(
                ROUTES, notification_manager=MagicMock(), NOTIFICATION_AVAILABLE=True
            ),
            patch.object(BarkNotificationProvider, "__init__", init),
        ):
            response = client.post("/api/test-bark", json=TEST_REQUEST)
        assert response.status_code == 200, response.get_data(as_text=True)
        body = sessions[0].bodies[0]
        assert body["level"] == "timeSensitive"
        assert extras(body)["isArchive"] == "0"
        assert body["ttl"] == 90
        assert body["group"] == "aiia"
        assert "volume" not in body  # the level is not critical
        assert "markdown" in body


# --------------------------------------------------------------------------------------------------
# G. One list of keys
# --------------------------------------------------------------------------------------------------
class TestTheKeysAreOneList:
    def test_the_numbers_the_documentation_gives_are_the_constants(self) -> None:
        """Written as plain numbers on purpose: the other tests import the constants, so they follow a change.

        These are the numbers of the two configuration pages, the template and the schemas; the
        budget and the hand-over limit are the ones in the changelog.
        """
        assert (BARK_VOLUME_MIN, BARK_VOLUME_MAX, BARK_VOLUME_DEFAULT) == (0, 10, 5)
        assert BARK_TTL_MAX == 31_536_000
        assert BARK_LINE_MAX == 100
        assert BARK_IMAGE_MAX == 2048
        assert BARK_PAYLOAD_BUDGET == 3500
        assert BARK_FULL_MESSAGE_MAX == 4000

    def test_the_template_has_every_option_at_its_default(self) -> None:
        template = tomllib.loads(
            (REPO / "config.toml.default").read_text(encoding="utf-8")
        )["notification"]
        for key, default in BARK_OPTION_DEFAULTS.items():
            assert key in template, key
            assert template[key] == default, key
            assert type(template[key]) is type(default), key

    def test_the_template_comments_name_the_valid_values(self) -> None:
        text = (REPO / "config.toml.default").read_text(encoding="utf-8")
        for level in BARK_LEVELS:
            assert level in text
        for mode in BARK_ARCHIVE_MODES:
            assert mode in text

    def test_the_two_models_and_the_routes_agree_on_the_keys(self) -> None:
        manager_fields = set(NotificationConfig.model_fields)
        section_fields = set(SECTION_MODELS["notification"].model_fields)
        for key in BARK_OPTION_DEFAULTS:
            assert key in manager_fields, key
            assert key in section_fields, key

    def test_the_openapi_document_names_the_values_the_code_accepts(
        self, client: FlaskClient
    ) -> None:
        spec = client.get("/apispec_1.json", environ_base=LOOPBACK).get_json()

        def properties(path: str) -> dict[str, Any]:
            parameters = spec["paths"][path]["post"]["parameters"]
            body = next(p for p in parameters if p.get("in") == "body")
            schema = body["schema"]
            if "$ref" in schema:
                schema = spec["definitions"][schema["$ref"].rsplit("/", 1)[-1]]
            return schema["properties"]

        update = properties("/api/update-notification-config")
        test = properties("/api/test-bark")
        for key in BARK_OPTION_DEFAULTS:
            assert camel_case_name(key) in update, key
            assert key in test, key
        assert update["barkLevel"]["enum"] == list(BARK_LEVELS)
        assert test["bark_level"]["enum"] == list(BARK_LEVELS)
        assert update["barkIsArchive"]["enum"] == list(BARK_ARCHIVE_MODES)
        assert test["bark_is_archive"]["enum"] == list(BARK_ARCHIVE_MODES)
        assert update["barkVolume"]["maximum"] == bark_options.BARK_VOLUME_MAX
        assert update["barkTtl"]["maximum"] == BARK_TTL_MAX

    ALTERNATIVES: ClassVar[dict[str, dict[str, Any]]] = {
        "bark_level": {"bark_level": "passive"},
        "bark_volume": {"bark_level": "critical", "bark_volume": 9},
        "bark_sound": {"bark_sound": "minuet"},
        "bark_call": {"bark_call": True},
        "bark_group": {"bark_group": "aiia"},
        "bark_is_archive": {"bark_is_archive": "always"},
        "bark_ttl": {"bark_ttl": 60},
        "bark_subtitle": {"bark_subtitle": "sub"},
        "bark_image": {"bark_image": "https://img.test/a.png"},
        "bark_markdown": {"bark_markdown": True},
        "bark_retract": {"bark_retract": True},
    }

    @pytest.mark.parametrize("key", sorted(BARK_OPTION_DEFAULTS))
    def test_no_setting_is_dead(self, key: str) -> None:
        """Every setting, moved off its default, changes the request. (``volume`` needs a level to count.)"""
        reference = {"bark_level": "critical"} if key == "bark_volume" else {}
        metadata = {"task_id": "t", BARK_FULL_MESSAGE_KEY: "the full prompt"}
        changed = push(self.ALTERNATIVES[key], metadata=metadata)
        assert changed != push(reference, metadata=metadata), key

    def test_the_alternatives_cover_every_setting(self) -> None:
        assert set(self.ALTERNATIVES) == set(BARK_OPTION_DEFAULTS)

    def test_payload_options_is_empty_for_the_defaults_and_only_then(self) -> None:
        assert payload_options(Config()) == {}
        assert payload_options(Config(**BARK_OPTION_DEFAULTS)) == {}
        assert payload_options(Config(bark_group="g")) == {"group": "g"}


# --------------------------------------------------------------------------------------------------
# H. The path the MCP server takes
# --------------------------------------------------------------------------------------------------
PROMPT = "# 请确认\n\n是否可以删除 `a -> b && c`？ <details> & 更多 " * 120


def dispatch_to_mock(message: str, **settings: Any) -> dict[str, Any]:
    mgr = MagicMock()
    mgr.config = MagicMock(**settings)
    with patch.object(server, "notification_manager", mgr):
        server._dispatch_new_task_notification(
            "t-1", message, WebUIConfig(host="127.0.0.1", port=18998)
        )
    mgr.send_notification.assert_called_once()
    return mgr.send_notification.call_args.kwargs


class TestWhatTheServerHandsOver:
    def test_the_full_prompt_is_in_the_event_only_when_markdown_is_on(self) -> None:
        on = dispatch_to_mock(PROMPT, bark_markdown=True)
        off = dispatch_to_mock(PROMPT, bark_markdown=False)
        assert on["metadata"][BARK_FULL_MESSAGE_KEY] == PROMPT[:BARK_FULL_MESSAGE_MAX]
        assert BARK_FULL_MESSAGE_KEY not in off["metadata"]

    def test_the_hand_over_stops_at_four_thousand_characters(self) -> None:
        """The event is written to the in-flight file, so the number is a promise, not a detail."""
        kwargs = dispatch_to_mock("x" * 5000, bark_markdown=True)
        assert len(kwargs["metadata"][BARK_FULL_MESSAGE_KEY]) == 4000
        kwargs = dispatch_to_mock("x" * 4000, bark_markdown=True)
        assert len(kwargs["metadata"][BARK_FULL_MESSAGE_KEY]) == 4000

    def test_the_summary_is_what_it_was(self) -> None:
        for flag in (True, False):
            kwargs = dispatch_to_mock(PROMPT, bark_markdown=flag)
            assert kwargs["message"] == summary_of(PROMPT)

    def test_a_short_prompt_is_handed_over_whole(self) -> None:
        kwargs = dispatch_to_mock("short", bark_markdown=True)
        assert kwargs["metadata"][BARK_FULL_MESSAGE_KEY] == "short"
        assert kwargs["message"] == "short"

    def test_the_manager_without_the_setting_hands_nothing_over(self) -> None:
        mgr = MagicMock()
        mgr.config = object()  # no bark_markdown attribute at all
        with patch.object(server, "notification_manager", mgr):
            server._dispatch_new_task_notification(
                "t-1", PROMPT, WebUIConfig(host="127.0.0.1", port=18998)
            )
        metadata = mgr.send_notification.call_args.kwargs["metadata"]
        assert BARK_FULL_MESSAGE_KEY not in metadata

    def test_a_real_manager_and_provider_send_a_push_that_fits(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        mgr, session = _real_manager()
        mgr.config.bark_markdown = True
        mgr.config.bark_level = "critical"
        mgr.config.bark_group = "aiia"
        monkeypatch.setattr(server, "notification_manager", mgr)
        try:
            server._dispatch_new_task_notification(
                "t-1", PROMPT, WebUIConfig(host="127.0.0.1", port=18998)
            )
        finally:
            mgr.shutdown(wait=True)
        pushed = _pushed(session)
        assert pushed["body"] == summary_of(PROMPT)
        assert pushed["markdown"].startswith("# 请确认")
        assert pushed["level"] == "critical"
        assert pushed["volume"] == "5"
        assert pushed["group"] == "aiia"
        assert apns_payload_size(pushed) <= APNS_LIMIT
        assert "full_message" not in pushed

    def test_with_markdown_off_the_push_has_none(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        mgr, session = _real_manager()
        monkeypatch.setattr(server, "notification_manager", mgr)
        try:
            server._dispatch_new_task_notification(
                "t-1", PROMPT, WebUIConfig(host="127.0.0.1", port=18998)
            )
        finally:
            mgr.shutdown(wait=True)
        pushed = _pushed(session)
        assert "markdown" not in pushed
        assert "level" not in pushed
