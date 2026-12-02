"""Record vectors for `ConfigManager` on real temp files, one step at a time.

A scenario names the files on disk and the path the manager gets. Its steps are calls on the
manager, edits of the file from outside, and the passing of fake time. After each step the
recorder keeps what the step returned and a summary of the state: the file the manager uses,
the hash of its text and its mode, whether a write happened, the hash of the config in memory,
whether the file counts as unreadable, how many saves wait, which callbacks ran, and the files
in the directory. The Rust replay takes the same steps and must reach the same summaries.

Time and threads are faked. The save timer is an entry in a list that a step fires. The file
watcher runs one pass per step. Modification times are set by hand, because two writes in a row
often get the same time from the file system. Hashes keep the file small. To see what Python
had at one step, run `--explain SCENARIO STEP`.

Run from the repository root:

    PYTHONPATH=src python tools/golden/vectors/config_manager.py
    PYTHONPATH=src python tools/golden/vectors/config_manager.py --explain SCENARIO STEP
"""

from __future__ import annotations

import base64
import copy
import hashlib
import json
import logging
import math
import os
import random
import shutil
import stat
import sys
import tempfile
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any, cast
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))

from _netgen import JSON_VALUES, ip_texts, lists_of_ips
from _util import isolate_config, tricky_strings, write_vectors

isolate_config()
logging.disable(logging.CRITICAL)

from loguru import logger as _loguru  # noqa: E402

_loguru.remove()

import tomlkit  # noqa: E402
from tomlkit.exceptions import TOMLKitError  # noqa: E402

from ai_intervention_agent import shared_types as st  # noqa: E402
from ai_intervention_agent.config_manager import (  # noqa: E402
    ConfigManager,
    find_default_config_template,
)
from ai_intervention_agent.exceptions import ConfigValidationError  # noqa: E402

ENV = "AI_INTERVENTION_AGENT_CONFIG_FILE"
SECTIONS = list(st.SECTION_MODELS)
FIELDS = {name: list(model.model_fields) for name, model in st.SECTION_MODELS.items()}
DEFAULTS = {name: model().model_dump() for name, model in st.SECTION_MODELS.items()}


class Fake:
    """The clocks and the counter of file times. Every scenario starts from the same values."""

    monotonic = 1000.0
    unix = 1_800_000_000.0
    stamp = 1_000_000_000


class FakeTimer:
    """`threading.Timer` that runs only when a step says so."""

    created: list[FakeTimer] = []

    def __init__(
        self,
        interval: float,
        function: Callable[[], None],
        args: Any = None,
        kwargs: Any = None,
    ) -> None:
        self.interval = interval
        self.function = function
        self.daemon = False
        self.cancelled = False
        self.fired = False
        FakeTimer.created.append(self)

    def start(self) -> None:
        pass

    def cancel(self) -> None:
        self.cancelled = True

    def live(self) -> bool:
        return not self.cancelled and not self.fired

    def fire(self) -> None:
        self.fired = True
        self.function()


class FakeThread:
    """A thread that never runs, for the start of the watcher."""

    def __init__(self, *args: Any, **kwargs: Any) -> None:
        pass

    def start(self) -> None:
        pass

    def join(self, timeout: float | None = None) -> None:
        pass


class OnePass:
    """A stop signal that lets the watcher loop make one pass and then ends it."""

    def __init__(self, manager: ConfigManager) -> None:
        self.manager = manager

    def is_set(self) -> bool:
        return False

    def wait(self, timeout: float | None = None) -> bool:
        self.manager._file_watcher_running = False
        return True


CALLS: list[str] = []


def make_callback(name: str, raises: bool = False) -> Callable[[], None]:
    def call() -> None:
        CALLS.append(name)
        if raises:
            raise RuntimeError(name)

    call.__name__ = name
    return call


CALLBACKS = {
    "a": make_callback("a"),
    "b": make_callback("b"),
    "bad": make_callback("bad", raises=True),
}

mock.patch.object(time, "monotonic", lambda: Fake.monotonic).start()
_real_strftime = time.strftime
mock.patch.object(
    time, "strftime", lambda fmt, when=None: _real_strftime(fmt, time.gmtime(Fake.unix))
).start()
mock.patch.object(threading, "Timer", FakeTimer).start()


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()[:12]


def dumps(value: Any) -> str:
    return json.dumps(value, indent=2, ensure_ascii=False)


def meaning(path: Path) -> str | None:
    """What a config file says, with the keys sorted, or None when it does not parse.

    The Rust replay compares this when a TOML file is laid out otherwise than tomlkit lays it
    out, so that only the layout may differ.
    """
    try:
        text = path.read_text(encoding="utf-8-sig")
        parsed = (
            tomlkit.parse(text).unwrap() if path.suffix == ".toml" else json.loads(text)
        )
        return json.dumps(plain(parsed), indent=2, ensure_ascii=False, sort_keys=True)
    except (OSError, ValueError, TypeError, SystemExit, TOMLKitError):
        return None


def plain(value: Any) -> Any:
    """A result as JSON can hold it. Non-finite floats become their Python text."""
    if isinstance(value, bool) or value is None:
        return value
    if isinstance(value, float):
        return value if math.isfinite(value) else repr(value)
    if isinstance(value, int):
        if not -(2**63) <= value < 2**63:
            raise SystemExit(f"{value} is outside the range of a 64-bit integer")
        return value
    if isinstance(value, dict):
        return {key: plain(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [plain(item) for item in value]
    return value


def kind(error: BaseException) -> str:
    """The class of a failure, in words that both languages use."""
    if isinstance(error, ConfigValidationError):
        return "validation"
    if isinstance(error, (OSError, RuntimeError)):
        return "io"
    if isinstance(error, (ValueError, TOMLKitError)):
        return "content"
    if isinstance(error, TypeError):
        return "type"
    return f"other:{type(error).__name__}"


def S(op: str, **fields: Any) -> dict[str, Any]:
    return {"op": op, **fields}


class Driver:
    def __init__(
        self, root: Path, corpus: dict[str, dict[str, Any]], setup: dict[str, Any]
    ) -> None:
        self.root = root
        self.corpus = corpus
        self.setup = setup
        self.mgr: ConfigManager | None = None
        self.file_key: tuple[int, int] | None = None

    def spec_bytes(self, spec: dict[str, Any]) -> bytes:
        if "corpus" in spec:
            spec = self.corpus[spec["corpus"]]
        if "b64" in spec:
            return base64.b64decode(spec["b64"])
        return cast(str, spec["text"]).encode("utf-8")

    def stamp(self, path: Path) -> None:
        Fake.stamp += 10
        os.utime(path, (Fake.stamp, Fake.stamp))

    def put(self, relative: str, spec: dict[str, Any]) -> None:
        path = self.root / relative
        if spec.get("dir"):
            path.mkdir(parents=True, exist_ok=True)
            return
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(self.spec_bytes(spec))
        os.chmod(path, spec.get("mode", 0o644))
        self.stamp(path)

    def relative(self, path: Path) -> str:
        try:
            return path.relative_to(self.root).as_posix()
        except ValueError:
            return str(path)

    def manager(self) -> ConfigManager:
        assert self.mgr is not None
        return self.mgr

    def open(self) -> dict[str, Any]:
        for relative, spec in self.setup.get("files", {}).items():
            self.put(relative, spec)
        env = self.setup.get("env")
        previous = os.environ.get(ENV)
        if env is None:
            argument = str(self.root / self.setup.get("config", "config.toml"))
        else:
            os.environ[ENV] = str(self.root) + os.sep + env if env else str(self.root)
            argument = "config.toml"
        try:
            self.mgr = ConfigManager(argument)
        finally:
            if previous is None:
                os.environ.pop(ENV, None)
            else:
                os.environ[ENV] = previous
        return self.record(False, None)

    def file_stamp(self) -> tuple[int, int] | None:
        try:
            info = self.manager().config_file.stat()
        except OSError:
            return None
        return (info.st_ino, info.st_mtime_ns)

    def run(self, step: dict[str, Any]) -> dict[str, Any]:
        step = copy.deepcopy(step)
        before = self.file_stamp()
        CALLS.clear()
        try:
            ret: Any = getattr(self, "op_" + step["op"])(step)
        except Exception as error:
            ret = {"error": kind(error)}
        return self.record(before != self.file_stamp(), ret)

    def record(self, wrote: bool, ret: Any) -> dict[str, Any]:
        mgr = self.manager()
        config_file = mgr.config_file
        file_hash = mode = data_hash = None
        try:
            file_hash = digest(config_file.read_bytes())
            mode = format(stat.S_IMODE(config_file.stat().st_mode), "o")
        except OSError:
            pass
        said = meaning(config_file)
        if said is not None:
            data_hash = digest(said.encode("utf-8"))
        listing = sorted(
            path.relative_to(self.root).as_posix() + ("/" if path.is_dir() else "")
            for path in self.root.rglob("*")
        )
        record = {
            "ret": plain(ret),
            "cfg": self.relative(config_file),
            "file": file_hash,
            "data": data_hash,
            "mode": mode,
            "wrote": wrote,
            "all": digest(dumps(mgr.get_all()).encode("utf-8")),
            "all_sorted": digest(
                json.dumps(
                    mgr.get_all(), indent=2, ensure_ascii=False, sort_keys=True
                ).encode("utf-8")
            ),
            "invalid": mgr.on_disk_config_invalid,
            "epoch": mgr.cache_epoch,
            "timers": sum(1 for timer in FakeTimer.created if timer.live()),
            "watching": mgr.is_file_watcher_running,
            "calls": list(CALLS),
            "dir": listing,
        }
        CALLS.clear()
        return record

    def op_get(self, step: dict[str, Any]) -> Any:
        return self.manager().get(step["key"], step.get("default"))

    def op_get_int(self, step: dict[str, Any]) -> Any:
        return self.manager().get_int(
            step["key"], step["default"], step.get("min"), step.get("max")
        )

    def op_get_float(self, step: dict[str, Any]) -> Any:
        return self.manager().get_float(
            step["key"], step["default"], step.get("min"), step.get("max")
        )

    def op_get_bool(self, step: dict[str, Any]) -> Any:
        return self.manager().get_bool(step["key"], step["default"])

    def op_get_str(self, step: dict[str, Any]) -> Any:
        return self.manager().get_str(
            step["key"], step["default"], step.get("max_length")
        )

    def op_set(self, step: dict[str, Any]) -> Any:
        self.manager().set(step["key"], step["value"], step.get("save", True))

    def op_update(self, step: dict[str, Any]) -> Any:
        self.manager().update(step["updates"], step.get("save", True))

    def op_update_section(self, step: dict[str, Any]) -> Any:
        mgr = self.manager()
        # The section cache is left out of the port. Without it every read is fresh, which is what
        # an empty cache gives.
        mgr._section_cache.clear()
        mgr.update_section(step["section"], step["updates"], step.get("save", True))

    def op_get_section(self, step: dict[str, Any]) -> Any:
        return self.manager().get_section(step["section"], use_cache=False)

    def op_force_save(self, step: dict[str, Any]) -> Any:
        self.manager().force_save()

    def op_reload(self, step: dict[str, Any]) -> Any:
        self.manager().reload()

    def op_shutdown(self, step: dict[str, Any]) -> Any:
        self.manager().shutdown()

    def op_fire_timer(self, step: dict[str, Any]) -> Any:
        live = [timer for timer in FakeTimer.created if timer.live()]
        if not live:
            return False
        live[0].fire()
        return True

    def op_advance(self, step: dict[str, Any]) -> Any:
        Fake.monotonic += step["seconds"]
        Fake.unix += step["seconds"]

    def op_write_file(self, step: dict[str, Any]) -> Any:
        self.put(step["path"], step)

    def op_edit_file(self, step: dict[str, Any]) -> Any:
        path = self.root / step["path"]
        text = path.read_text(encoding="utf-8")
        path.write_text(
            text.replace(step["find"], step["replace"], 1),
            encoding="utf-8",
            newline="",
        )
        self.stamp(path)

    def op_delete_file(self, step: dict[str, Any]) -> Any:
        (self.root / step["path"]).unlink(missing_ok=True)

    def op_touch(self, step: dict[str, Any]) -> Any:
        self.stamp(self.root / step["path"])

    def op_register(self, step: dict[str, Any]) -> Any:
        self.manager().register_config_change_callback(CALLBACKS[step["name"]])

    def op_unregister(self, step: dict[str, Any]) -> Any:
        self.manager().unregister_config_change_callback(CALLBACKS[step["name"]])

    def op_trigger(self, step: dict[str, Any]) -> Any:
        self.manager()._trigger_config_change_callbacks()

    def op_start_watcher(self, step: dict[str, Any]) -> Any:
        with mock.patch.object(threading, "Thread", FakeThread):
            self.manager().start_file_watcher(interval=step.get("interval", 2.0))

    def op_stop_watcher(self, step: dict[str, Any]) -> Any:
        self.manager().stop_file_watcher()

    def op_poll(self, step: dict[str, Any]) -> Any:
        mgr = self.manager()
        epoch = mgr.cache_epoch
        was_running = mgr._file_watcher_running
        mgr._file_watcher_running = True
        try:
            mgr._file_watcher_loop(cast("threading.Event", OnePass(mgr)))
        finally:
            mgr._file_watcher_running = was_running
        return mgr.cache_epoch != epoch

    def op_get_ns(self, step: dict[str, Any]) -> Any:
        return self.manager().get_network_security_config()

    def op_set_ns(self, step: dict[str, Any]) -> Any:
        self.manager().set_network_security_config(
            step["config"], step.get("save", True), step.get("trigger", True)
        )

    def op_update_ns(self, step: dict[str, Any]) -> Any:
        self.manager().update_network_security_config(
            step["updates"], step.get("save", True), step.get("trigger", True)
        )

    def op_export(self, step: dict[str, Any]) -> Any:
        return self.manager().export_config(step.get("include_ns", False))

    def op_import(self, step: dict[str, Any]) -> Any:
        return self.manager().import_config(
            step["data"], step.get("merge", True), step.get("save", True)
        )

    def op_backup(self, step: dict[str, Any]) -> Any:
        relative = step.get("path")
        target = None if relative is None else str(self.root / relative)
        return self.relative(Path(self.manager().backup_config(target)))

    def op_restore(self, step: dict[str, Any]) -> Any:
        return self.manager().restore_config(str(self.root / step["path"]))


def reset_fakes() -> None:
    Fake.monotonic = 1000.0
    Fake.unix = 1_800_000_000.0
    Fake.stamp = 1_000_000_000
    FakeTimer.created.clear()
    CALLS.clear()


def run_scenario(
    corpus: dict[str, dict[str, Any]],
    scenario: dict[str, Any],
    seen: Callable[[int, Driver, dict[str, Any]], None] | None = None,
) -> list[dict[str, Any]]:
    reset_fakes()
    root = Path(tempfile.mkdtemp(prefix="aiia-manager-"))
    try:
        driver = Driver(root, corpus, scenario["setup"])
        out = [driver.open()]
        if seen:
            seen(0, driver, out[-1])
        for index, step in enumerate(scenario["steps"], start=1):
            out.append(driver.run(step))
            if seen:
                seen(index, driver, out[-1])
        return out
    finally:
        shutil.rmtree(root, ignore_errors=True)


# The files that scenarios start from.

SMALL_JSON = {
    "notification": {"enabled": False, "sound_volume": 30},
    "web_ui": {"port": 9001},
}
JSON_WITH_NS = {
    "notification": {"enabled": True},
    "network_security": {
        "bind_interface": "0.0.0.0",
        "allowed_networks": ["127.0.0.0/8", "10.1.0.0/16"],
        "blocked_ips": ["10.1.0.9"],
        "api_token": "token-0123456789abcdef",
    },
    "web_ui": {"port": 9002},
    "extra": {"x": 1},
}


def corpus_files() -> dict[str, dict[str, Any]]:
    template_path = find_default_config_template()
    assert template_path is not None
    template = Path(template_path).read_text(encoding="utf-8")
    texts = {
        "template": template,
        "template_crlf": template.replace("\n", "\r\n"),
        "template_bom": "\ufeff" + template,
        "minimal": "[notification]\nenabled = false\nsound_volume = 40\n",
        "comments": (
            "# My settings\n# keep this comment\n\n"
            "[notification]\nenabled = true   # master switch\nweb_timeout = 8000\n"
            "sound_volume = 55 # loud\n\n"
            '[web_ui]\nhost = "0.0.0.0"\nport = 9000\n\n'
            "[custom]\nanswer = 42\nnested = { a = 1, b = [1, 2] }\n\n"
            '[[tools]]\nname = "x"\n\n'
            '[feedback]\nresubmit_prompt = "go on"\nbackend_max_wait = 90\n'
        ),
        "ns_custom": (
            "[notification]\nenabled = true\n\n# who may connect\n[network_security]\n"
            'bind_interface = "0.0.0.0"  # lan\n'
            'allowed_networks = ["127.0.0.0/8", "192.168.1.0/24"]\n'
            'blocked_ips = ["192.168.1.66"]\ntrusted_hosts = ["example.org"]\n'
            "trusted_proxy_hops = 2\naccess_control_enabled = true\n"
            'api_token = "token-0123456789abcdef"\n'
            'api_token_rotated_at = "2026-01-01T00:00:00Z"\n\n'
            "[web_ui]\nport = 9003\n"
        ),
        "ns_not_table": "[notification]\nenabled = true\n\nnetwork_security = 5\n",
        "ns_bad_blocked": (
            '[notification]\nenabled = true\n\n[network_security]\nblocked_ips = "x"\n'
        ),
        "ns_bad_items": (
            "[network_security]\n"
            'allowed_networks = ["127.0.0.0/8", "nonsense", "10.0.0.0/33", 5]\n'
            'bind_interface = "somewhere"\ntrusted_proxy_hops = "many"\n'
            'api_token = "short"\napi_token_rotated_at = "yesterday"\n'
        ),
        "bad_toml": "[notification\nenabled = true\n",
        "bad_toml_key": "[notification]\nenabled = true\nenabled = false\n",
        "bad_toml_table": "[notification]\nenabled = true\n[notification]\nport = 1\n",
        "empty": "",
        "blank": "\n\n  \n",
        "legacy": (
            "[feedback]\ntimeout = 77\nauto_resubmit_timeout = 55\n\n"
            "[web_ui]\nmax_retries = 7\nretry_delay = 1.5\ntimeout = 12\n"
        ),
        "legacy_both": (
            "[feedback]\ntimeout = 77\nbackend_max_wait = 99\n\n"
            "[web_ui]\nmax_retries = 7\nhttp_max_retries = 2\n"
        ),
        "json_small": dumps(SMALL_JSON) + "\n",
        "json_ns": dumps(JSON_WITH_NS) + "\n",
        "json_ns_first": dumps(
            {
                "network_security": JSON_WITH_NS["network_security"],
                "web_ui": {"port": 1},
            }
        ),
        "json_dup_lists": (
            '{\n  "network_security": {\n    "allowed_networks": [\n      "127.0.0.1"\n    ],\n'
            '    "allowed_networks": [\n      "10.0.0.1"\n    ]\n  }\n}\n'
        ),
        "json_dup_blocked": (
            '{\n  "network_security": {\n    "blocked_ips": [],\n    "blocked_ips": []\n  }\n}\n'
        ),
        "json_array": "[1, 2]",
        "json_null": "null",
        "json_scalar": "5",
        "json_invalid": "{",
        "json_bom": "\ufeff" + dumps(SMALL_JSON),
        "jsonc_full": (
            "// legacy settings\n{\n  /* notification */\n"
            '  "notification": {"enabled": false, "sound_volume": 33,},\n'
            '  "mdns": {"enabled": null, "hostname": "x.local"},\n'
            '  "feedback": {"timeout": 77, "auto_resubmit_timeout": 55},\n'
            '  "web_ui": {"max_retries": 7, "retry_delay": 1.5, "timeout": 12, "port": 9100,},\n'
            '  "custom": {"a": [1, 2, {"b": 3}], "c": "text"},\n}\n'
        ),
        "jsonc_scalars": (
            '{"top": 5, "notification": 5, "flag": true, "web_ui": {"port": 9101}}'
        ),
        "jsonc_null": '{"notification": {"enabled": null}, "custom": {"x": null}}',
        "jsonc_mdns": '{"mdns": {"enabled": false}, "web_ui": {"port": 9102}}',
        "jsonc_mdns_text": '{"mdns": "on", "web_ui": {"port": 9103}}',
        "jsonc_quirk": '{"custom": {"text": "a, ] b", "other": [1, 2,]}}',
    }
    corpus: dict[str, dict[str, Any]] = {
        name: {"text": text} for name, text in texts.items()
    }
    corpus["not_utf8"] = {"b64": base64.b64encode(b"\xff\xfe[notification]\n").decode()}
    return corpus


def setup_for(
    corpus_name: str | None, config: str = "config.toml", **extra: Any
) -> dict[str, Any]:
    setup: dict[str, Any] = {"config": config}
    if corpus_name is not None:
        setup["files"] = {config: {"corpus": corpus_name, **extra}}
    return setup


PROBE = [S("get_section", section=name) for name in SECTIONS] + [
    S("get", key="notification.enabled"),
    S("get", key="nope.x", default=7),
]
SAVE_PROBE = [
    S("set", key="notification.sound_volume", value=33),
    S("fire_timer"),
    S("set", key="web_ui.port", value=9123, save=False),
    S("force_save"),
    S("reload"),
]


def startup_scenarios() -> list[dict[str, Any]]:
    bases: list[tuple[str, dict[str, Any]]] = [
        ("missing_toml", {}),
        ("missing_toml_nested", {"config": "a/b/config.toml"}),
        ("missing_json", {"config": "config.json"}),
        ("missing_jsonc_explicit", {"config": "config.jsonc"}),
        ("missing_upper_extension", {"config": "Config.TOML"}),
        ("missing_no_extension", {"config": "config"}),
        ("dir_as_config", {"files": {"config.toml": {"dir": True}}}),
        (
            "parent_is_file",
            {"config": "blocker/config.toml", "files": {"blocker": {"text": "x"}}},
        ),
    ]
    for name in [
        "template",
        "template_crlf",
        "template_bom",
        "minimal",
        "comments",
        "ns_custom",
        "ns_not_table",
        "ns_bad_blocked",
        "ns_bad_items",
        "bad_toml",
        "bad_toml_key",
        "bad_toml_table",
        "empty",
        "blank",
        "not_utf8",
        "legacy",
        "legacy_both",
    ]:
        bases.append((name, setup_for(name)))
    for name in [
        "json_small",
        "json_ns",
        "json_ns_first",
        "json_dup_lists",
        "json_dup_blocked",
        "json_array",
        "json_null",
        "json_scalar",
        "json_invalid",
        "json_bom",
        "empty",
        "not_utf8",
    ]:
        bases.append((f"json_{name}", setup_for(name, "config.json")))
    bases.append(("jsonc_explicit_comments", setup_for("jsonc_full", "config.jsonc")))
    return [
        {"id": f"start_{name}", "setup": setup, "steps": PROBE + SAVE_PROBE}
        for name, setup in bases
    ]


def migration_scenarios() -> list[dict[str, Any]]:
    out = []

    def add(name: str, setup: dict[str, Any], steps: list[dict[str, Any]]) -> None:
        out.append({"id": f"migrate_{name}", "setup": setup, "steps": steps})

    after = [
        S("get_section", section="notification"),
        S("get_section", section="web_ui"),
        S("get_section", section="feedback"),
        S("get_section", section="mdns"),
        S("set", key="notification.sound_volume", value=21),
        S("fire_timer"),
        S("reload"),
    ]
    for name, base, extension in [
        ("json", "json_small", "json"),
        ("jsonc_full", "jsonc_full", "jsonc"),
        ("jsonc_scalars", "jsonc_scalars", "jsonc"),
        ("jsonc_null", "jsonc_null", "jsonc"),
        ("jsonc_mdns", "jsonc_mdns", "jsonc"),
        ("jsonc_mdns_text", "jsonc_mdns_text", "jsonc"),
        ("jsonc_quirk", "jsonc_quirk", "jsonc"),
        ("json_with_ns", "json_ns", "json"),
        ("invalid_json", "json_invalid", "json"),
        ("array_top", "json_array", "json"),
        ("empty", "empty", "json"),
        ("bom", "json_bom", "json"),
        ("upper_extension", "json_small", "JSON"),
        ("legacy_in_json", "json_small", "jsonc"),
    ]:
        file = f"legacy.{extension}"
        add(name, {"files": {file: {"corpus": base}}, "env": file}, after)
    add(
        "target_exists",
        {
            "files": {
                "legacy.json": {"corpus": "json_small"},
                "legacy.toml": {"corpus": "minimal"},
            },
            "env": "legacy.json",
        },
        after,
    )
    add(
        "backup_exists",
        {
            "files": {
                "legacy.json": {"corpus": "json_small"},
                "legacy.json.bak": {"text": "old backup"},
            },
            "env": "legacy.json",
        },
        after,
    )
    add(
        "env_directory_with_slash",
        {"env": "sub/"},
        [
            S("get_section", section="notification"),
            S("set", key="web_ui.port", value=1),
        ],
    )
    add(
        "env_existing_directory",
        {"files": {"sub/keep.txt": {"text": "x"}}, "env": "sub"},
        [S("get_section", section="web_ui"), S("force_save")],
    )
    add(
        "env_missing_json",
        {"env": "x.json"},
        [S("get_section", section="web_ui"), S("set", key="web_ui.port", value=2)],
    )
    add(
        "env_missing_toml_file",
        {"env": "custom.toml"},
        [S("get_section", section="web_ui")],
    )
    add(
        "env_toml_existing",
        {"files": {"custom.toml": {"corpus": "comments"}}, "env": "custom.toml"},
        [S("get_section", section="web_ui"), S("set", key="web_ui.port", value=3)],
    )
    add(
        "env_root_directory",
        {"env": ""},
        [S("get_section", section="web_ui")],
    )
    return out


def raw_values(kind_name: str, flavor: str) -> list[Any]:
    """Candidate values for one kind of field. `valid` fits, `range` is extreme, `wrong` has the wrong type."""
    table: dict[str, dict[str, list[Any]]] = {
        "bool": {
            "valid": [True, False],
            "range": [2, -1, "yes", "off", 0.0],
            "wrong": ["maybe", [1], {}, ""],
        },
        "int": {
            "valid": [7, 0, 100, 5],
            "range": [-5, 10**9, 2**40, 1, 65536],
            "wrong": ["abc", [1], "7", 2.5, True, "", "7.9"],
        },
        "float": {
            "valid": [2.5, 0.0, 1.0],
            "range": [-3.5, 1e9, 1e-9],
            "wrong": ["abc", [1], "2.5", True],
        },
        "str": {
            "valid": ["x", "hello world", "", "auto"],
            "range": ["y" * 300, "z" * 5000, " padded "],
            "wrong": [5, [1], True, {"a": 1}, 2.5],
        },
        "list": {
            "valid": [["a", "b"], [], ["127.0.0.1"]],
            "range": [["x"] * 40, [str(i) for i in range(40)], ["a", "a"]],
            "wrong": ["single", 5, [1], {"a": 1}, [["x"]], True],
        },
    }
    return table[kind_name][flavor]


def field_kind(default: Any) -> str:
    if isinstance(default, bool):
        return "bool"
    if isinstance(default, int):
        return "int"
    if isinstance(default, float):
        return "float"
    if isinstance(default, list):
        return "list"
    return "str"


def picks_for(section: str, flavor: str, shift: int) -> dict[str, Any]:
    """One value of the given flavor for every field of a section. `shift` picks another one."""
    picks: dict[str, Any] = {}
    for index, (field, default) in enumerate(DEFAULTS[section].items()):
        options = raw_values(field_kind(default), flavor)
        picks[field] = options[(index + shift) % len(options)]
    return picks


def section_scenarios() -> list[dict[str, Any]]:
    out = []
    for section in SECTIONS:
        for flavor in ("valid", "range", "wrong"):
            picks = picks_for(section, flavor, 0)
            other = picks_for(section, flavor, 1)
            steps: list[dict[str, Any]] = []
            for index, (field, value) in enumerate(picks.items()):
                steps.append(S("set", key=f"{section}.{field}", value=value))
                if index % 5 == 4:
                    steps.append(S("fire_timer"))
            steps += [
                S("fire_timer"),
                S("get_section", section=section),
                S("force_save"),
                S("reload"),
                S("get_section", section=section),
            ]
            out.append(
                {
                    "id": f"sections_set_{section}_{flavor}",
                    "setup": setup_for("template"),
                    "steps": steps,
                }
            )
            keys = {f"{section}.{field}": value for field, value in picks.items()}
            other_keys = {f"{section}.{field}": value for field, value in other.items()}
            out.append(
                {
                    "id": f"sections_update_{section}_{flavor}",
                    "setup": setup_for("comments"),
                    "steps": [
                        S("update", updates=keys),
                        S("fire_timer"),
                        S("get_section", section=section),
                        S("update", updates=keys),
                        S("update", updates=other_keys, save=False),
                        S("force_save"),
                        S("reload"),
                        S("get_section", section=section),
                    ],
                }
            )
            out.append(
                {
                    "id": f"sections_update_section_{section}_{flavor}",
                    "setup": setup_for("minimal"),
                    "steps": [
                        S("update_section", section=section, updates=picks),
                        S("fire_timer"),
                        S("get_section", section=section),
                        S("update_section", section=section, updates=picks),
                        S("update_section", section=section, updates=other, save=False),
                        S("force_save"),
                        S("reload"),
                        S("get_section", section=section),
                    ],
                }
            )
    for flavor in ("valid", "range", "wrong"):
        out.append(
            {
                "id": f"sections_json_{flavor}",
                "setup": setup_for("json_small", "config.json"),
                "steps": [
                    S(
                        "update_section",
                        section="notification",
                        updates=picks_for("notification", flavor, 0),
                    ),
                    S("fire_timer"),
                    S("get_section", section="notification"),
                    S("set", key="notification.enabled", value=True),
                    S("force_save"),
                    S("reload"),
                    S("get_section", section="notification"),
                ],
            }
        )
    return out


def semantic_scenarios() -> list[dict[str, Any]]:
    out = []

    def add(name: str, setup: dict[str, Any], steps: list[dict[str, Any]]) -> None:
        out.append({"id": name, "setup": setup, "steps": steps})

    template = setup_for("template")
    add(
        "save_debounce",
        template,
        [
            S("set", key="notification.sound_volume", value=10),
            S("set", key="notification.sound_volume", value=11),
            S("set", key="web_ui.port", value=9000),
            S("fire_timer"),
            S("fire_timer"),
            S("get", key="notification.sound_volume"),
        ],
    )
    add(
        "save_same_value_skipped",
        template,
        [
            S("register", name="a"),
            S("set", key="notification.enabled", value=True),
            S("set", key="notification.web_enabled", value=1),
            S("set", key="notification.sound_volume", value=80.0),
            S("set", key="feedback.skill_dirs", value=["auto"]),
            S("update", updates={"notification.enabled": True, "web_ui.port": 8080}),
            S("update_section", section="web_ui", updates={"port": 8080.0}),
            S("fire_timer"),
        ],
    )
    add(
        "save_without_save_flag",
        template,
        [
            S("set", key="notification.sound_volume", value=11, save=True),
            S("set", key="notification.sound_volume", value=12, save=False),
            S("fire_timer"),
            S("set", key="web_ui.port", value=1234, save=False),
            S("get", key="web_ui.port"),
            S("force_save"),
        ],
    )
    add(
        "save_back_to_original_skips_write",
        template,
        [
            S("set", key="notification.sound_volume", value=11),
            S("set", key="notification.sound_volume", value=80),
            S("fire_timer"),
            S("force_save"),
        ],
    )
    add(
        "save_external_edit_wins",
        template,
        [
            S("set", key="notification.sound_volume", value=11),
            S(
                "edit_file",
                path="config.toml",
                find="port = 8080",
                replace="port = 7777",
            ),
            S("fire_timer"),
            S("get", key="notification.sound_volume"),
            S("get", key="web_ui.port"),
            S("set", key="notification.sound_volume", value=12),
            S("force_save"),
            S("get", key="web_ui.port"),
        ],
    )
    add(
        "save_reload_cancels_timer",
        template,
        [
            S("set", key="notification.sound_volume", value=11),
            S("reload"),
            S("fire_timer"),
            S("get", key="notification.sound_volume"),
        ],
    )
    add(
        "save_shutdown_flushes",
        template,
        [
            S("set", key="notification.sound_volume", value=11),
            S("shutdown"),
            S("shutdown"),
            S("fire_timer"),
        ],
    )
    add(
        "save_shutdown_without_change_keeps_file",
        setup_for("minimal"),
        [S("shutdown"), S("get_section", section="notification")],
    )
    add(
        "save_shutdown_after_update_section",
        setup_for("minimal"),
        [
            S("update_section", section="notification", updates={"debug": True}),
            S("shutdown"),
        ],
    )
    add(
        "save_file_deleted_then_saved",
        template,
        [
            S("delete_file", path="config.toml"),
            S("set", key="notification.sound_volume", value=11),
            S("fire_timer"),
            S("reload"),
        ],
    )
    add(
        "save_new_file_when_original_missing",
        {"config": "config.toml"},
        [
            S("delete_file", path="config.toml"),
            S("force_save"),
            S("set", key="web_ui.port", value=1),
            S("fire_timer"),
        ],
    )
    add(
        "save_keeps_mode_of_file",
        {"files": {"config.toml": {"corpus": "template", "mode": 0o640}}},
        [S("set", key="web_ui.port", value=1), S("fire_timer")],
    )
    add(
        "save_after_empty_original",
        setup_for("empty"),
        [
            S("set", key="web_ui.port", value=1),
            S("fire_timer"),
            S("force_save"),
        ],
    )
    add(
        "save_type_error_stays_pending",
        template,
        [
            S("set", key="notification.enabled.inner", value=1),
            S("force_save"),
            S("fire_timer"),
            S("set", key="web_ui.port", value=2),
            S("force_save"),
            S("reload"),
            S("force_save"),
        ],
    )
    add(
        "save_none_cannot_be_written_to_toml",
        template,
        [
            S("set", key="custom.value", value=None),
            S("force_save"),
            S("fire_timer"),
            S("get", key="custom.value"),
            S("reload"),
            S("get", key="custom.value"),
        ],
    )
    add(
        "save_none_in_json",
        setup_for("json_small", "config.json"),
        [
            S("set", key="custom.value", value=None),
            S("force_save"),
            S("reload"),
            S("get", key="custom.value", default="gone"),
        ],
    )
    add(
        "save_through_non_table",
        template,
        [
            S("set", key="a.b.c.d", value=1),
            S("set", key="web_ui.port.x", value=1),
            S("update", updates={"web_ui.host.x.y": 1, "notification.enabled": False}),
            S("force_save"),
            S("get_section", section="web_ui"),
            S("get", key="a"),
        ],
    )
    add(
        "save_unchanged_skips_write",
        template,
        [S("force_save"), S("set", key="web_ui.port", value=8080), S("fire_timer")],
    )
    add(
        "save_json_keeps_order_and_ns",
        setup_for("json_ns", "config.json"),
        [
            S("set", key="notification.enabled", value=False),
            S("set", key="newsection.key", value="v"),
            S("fire_timer"),
            S("get_ns"),
            S("update_section", section="web_ui", updates={"port": 9999}),
            S("fire_timer"),
            S("reload"),
            S("get_section", section="web_ui"),
        ],
    )
    add(
        "save_json_ns_first",
        setup_for("json_ns_first", "config.json"),
        [S("set", key="notification.enabled", value=False), S("fire_timer")],
    )
    add(
        "save_json_without_original",
        {"config": "config.json"},
        [
            S("set", key="notification.enabled", value=False),
            S("fire_timer"),
            S("set", key="web_ui.port", value=1),
            S("force_save"),
        ],
    )
    add(
        "update_section_flow",
        template,
        [
            S("update_section", section="web_ui", updates={"port": 8080}),
            S("update_section", section="web_ui", updates={"port": 8081, "extra": 1}),
            S("fire_timer"),
            S("update_section", section="custom", updates={"a": 1}),
            S("update_section", section="custom.deep", updates={"x": {"y": 1}}),
            S("get_section", section="custom.deep"),
            S("get_section", section="custom"),
            S("update_section", section="notification", updates={}),
            S("fire_timer"),
            S("update_section", section="web_ui", updates={"port": 5}, save=False),
            S("force_save"),
        ],
    )
    add(
        "update_section_unreadable_value",
        template,
        [
            S("update_section", section="notification", updates={"enabled": "maybe"}),
            S("get_section", section="notification"),
            S("update_section", section="notification", updates={"enabled": True}),
            S("update_section", section="notification", updates={"enabled": "maybe"}),
            S("fire_timer"),
        ],
    )
    add(
        "update_batch",
        template,
        [
            S(
                "update",
                updates={
                    "notification.enabled": False,
                    "web_ui.port": 8080,
                    "custom.new": [1, 2],
                },
            ),
            S("update", updates={}),
            S("update", updates={"web_ui.port": 8080}),
            S("fire_timer"),
            S("update", updates={"mdns.enabled": "off"}, save=False),
            S("update", updates={"feedback.backend_max_wait": 5, "": 1}),
            S("force_save"),
            S("get", key=""),
        ],
    )
    add(
        "callbacks",
        template,
        [
            S("register", name="a"),
            S("register", name="a"),
            S("register", name="b"),
            S("register", name="bad"),
            S("set", key="web_ui.port", value=1),
            S("set", key="web_ui.port", value=1),
            S("unregister", name="a"),
            S("update", updates={"web_ui.port": 2}),
            S("update_section", section="web_ui", updates={"port": 3}),
            S("trigger"),
            S("unregister", name="a"),
            S("reload"),
            S("fire_timer"),
            S("update_section", section="web_ui", updates={"port": 3}),
            S("unregister", name="bad"),
            S("trigger"),
        ],
    )
    add(
        "typed_getters",
        template,
        typed_getter_steps(),
    )
    return out


def typed_getter_steps() -> list[dict[str, Any]]:
    values: list[Any] = [
        7,
        7.9,
        -7.9,
        True,
        False,
        None,
        "7",
        " 7 ",
        "7.9",
        "1_0",
        "٣",
        "abc",
        "",
        "true",
        "YES",
        "off",
        "2",
        "inf",
        "-inf",
        "nan",
        "1e3",
        [],
        [1],
        {},
        {"a": 1},
        "😀" * 10,
        "x" * 40,
        0,
        2**40,
        -(2**40),
    ]
    steps: list[dict[str, Any]] = []
    for value in values:
        steps.append(S("set", key="custom.raw", value=value, save=False))
        steps.append(S("get_int", key="custom.raw", default=3))
        steps.append(S("get_int", key="custom.raw", default=3, min=5, max=50))
        steps.append(S("get_int", key="custom.raw", default=3, min=5))
        steps.append(S("get_int", key="custom.raw", default=3, max=5))
        steps.append(S("get_float", key="custom.raw", default=1.5))
        steps.append(S("get_float", key="custom.raw", default=1.5, min=0.5, max=9.5))
        steps.append(S("get_float", key="custom.raw", default=1.5, max=2.5))
        steps.append(S("get_bool", key="custom.raw", default=False))
        steps.append(S("get_bool", key="custom.raw", default=True))
        steps.append(S("get_str", key="custom.raw", default="dflt"))
        steps.append(S("get_str", key="custom.raw", default="dflt", max_length=5))
    steps += [
        S("get_int", key="custom.missing", default=4, min=5, max=9),
        S("get_int", key="custom.missing", default=40, min=5, max=9),
        S("get_str", key="custom.missing", default="long default", max_length=4),
        S("get_str", key="custom.missing", default="long default", max_length=0),
        S("get_bool", key="custom.missing", default=True),
        S("get_float", key="custom.missing", default=2),
    ]
    return steps


def netsec_scenarios() -> list[dict[str, Any]]:
    out = []

    def add(name: str, setup: dict[str, Any], steps: list[dict[str, Any]]) -> None:
        out.append({"id": f"ns_{name}", "setup": setup, "steps": steps})

    custom = setup_for("ns_custom")
    add(
        "defaults_cache_and_ttl",
        setup_for("minimal"),
        [
            S("get_ns"),
            S("get_ns"),
            S("advance", seconds=29),
            S("get_ns"),
            S("advance", seconds=2),
            S("get_ns"),
        ],
    )
    add(
        "missing_file",
        {},
        [
            S("get_ns"),
            S("delete_file", path="config.toml"),
            S("advance", seconds=31),
            S("get_ns"),
            S("get_section", section="network_security"),
        ],
    )
    add(
        "custom_values",
        custom,
        [
            S("get_ns"),
            S("get_section", section="network_security"),
            S("export", include_ns=True),
            S("export", include_ns=False),
        ],
    )
    add(
        "set_whole_section",
        custom,
        [
            S("get_ns"),
            S(
                "set_ns",
                config={
                    "bind_interface": "127.0.0.1",
                    "allowed_networks": ["127.0.0.1"],
                    "blocked_ips": ["1.2.3.4"],
                    "trusted_hosts": ["a.example"],
                    "trusted_proxy_hops": 3,
                    "access_control_enabled": False,
                    "api_token": "token-abcdefghijklmnop",
                },
            ),
            S("get_ns"),
            S("set_ns", config={}, trigger=False),
            S("get_ns"),
            S("set_ns", config={"enable_access_control": False}, save=False),
            S("get_ns"),
            S("force_save"),
        ],
    )
    add(
        "update_fields",
        custom,
        [
            S("register", name="a"),
            S("update_ns", updates={"blocked_ips": ["9.9.9.9"], "bogus": 1}),
            S("update_ns", updates={"enable_access_control": False}),
            S("update_ns", updates={"api_token": "token-zzzzzzzzzzzzzzzz"}),
            S("update_ns", updates={"api_token": ""}),
            S("update_ns", updates={}, trigger=False),
            S("update_ns", updates={"bind_interface": "nonsense"}),
            S("update_ns", updates={"allowed_networks": "not a list"}),
            S("update_ns", updates={"trusted_proxy_hops": 99}, save=False),
            S("get_ns"),
            S("reload"),
            S("get_ns"),
        ],
    )
    add(
        "through_set_and_update",
        custom,
        [
            S("set", key="network_security.allowed_networks", value=["10.0.0.0/8"]),
            S("set", key="network_security.a.b", value=1),
            S("set", key="network_security.", value=1),
            S("set", key="network_security", value="text"),
            S("set", key="network_security", value={"trusted_hosts": ["z.example"]}),
            S("update", updates={"network_security": {"blocked_ips": []}}),
            S(
                "update",
                updates={
                    "network_security.trusted_proxy_hops": 4,
                    "notification.enabled": False,
                },
            ),
            S("update", updates={"network_security.x.y": 1}),
            S("update", updates={"network_security.api_token_rotated_at": "x"}),
            S(
                "update_section",
                section="network_security",
                updates={"blocked_ips": ["5.5.5.5"]},
            ),
            S("fire_timer"),
            S("get_ns"),
            S("get", key="network_security"),
            S("get", key="network_security.blocked_ips", default="none"),
        ],
    )
    add(
        "corrupt_after_good",
        custom,
        [
            S("get_ns"),
            S("write_file", path="config.toml", corpus="bad_toml"),
            S("advance", seconds=31),
            S("get_ns"),
            S("write_file", path="config.toml", corpus="ns_not_table"),
            S("advance", seconds=31),
            S("get_ns"),
            S("write_file", path="config.toml", corpus="ns_bad_blocked"),
            S("advance", seconds=31),
            S("get_ns"),
            S("write_file", path="config.toml", corpus="ns_custom"),
            S("advance", seconds=31),
            S("get_ns"),
        ],
    )
    add(
        "corrupt_first",
        setup_for("bad_toml"),
        [
            S("get_ns"),
            S("advance", seconds=31),
            S("get_ns"),
            S("set_ns", config={"blocked_ips": ["1.1.1.1"]}),
            S("update_ns", updates={"blocked_ips": ["1.1.1.1"]}),
            S("get_section", section="network_security"),
        ],
    )
    add(
        "not_table_first",
        setup_for("ns_not_table"),
        [S("get_ns"), S("advance", seconds=31), S("get_ns"), S("reload"), S("get_ns")],
    )
    add(
        "bad_blocked_first",
        setup_for("ns_bad_blocked"),
        [S("get_ns"), S("get_section", section="notification")],
    )
    add(
        "bad_items_validated",
        setup_for("ns_bad_items"),
        [S("get_ns"), S("export", include_ns=True)],
    )
    add(
        "write_refused_when_invalid",
        setup_for("bad_toml"),
        [
            S("update_ns", updates={"trusted_hosts": ["x.example"]}),
            S("update_ns", updates={"trusted_hosts": ["x.example"]}, save=False),
            S("get_ns"),
            S("write_file", path="config.toml", corpus="ns_custom"),
            S("poll"),
            S("update_ns", updates={"trusted_hosts": ["x.example"]}),
            S("get_ns"),
        ],
    )
    add(
        "write_after_external_edit",
        custom,
        [
            S("get_ns"),
            S(
                "edit_file",
                path="config.toml",
                find="port = 9003",
                replace="port = 9004",
            ),
            S("update_ns", updates={"trusted_hosts": ["y.example"]}),
            S("get", key="web_ui.port"),
            S("get_ns"),
        ],
    )
    add(
        "write_after_external_break",
        custom,
        [
            S("write_file", path="config.toml", corpus="bad_toml"),
            S("update_ns", updates={"trusted_hosts": ["y.example"]}),
            S("get_ns"),
        ],
    )
    add(
        "write_when_file_missing",
        custom,
        [
            S("delete_file", path="config.toml"),
            S("update_ns", updates={"trusted_hosts": ["y.example"]}),
            S("get_ns"),
            S("get_section", section="web_ui"),
        ],
    )
    add(
        "write_to_empty_file",
        setup_for("empty"),
        [S("update_ns", updates={"trusted_hosts": ["y.example"]}), S("reload")],
    )
    add(
        "write_to_blank_file",
        setup_for("blank"),
        [S("update_ns", updates={"trusted_hosts": ["y.example"]}), S("reload")],
    )
    add(
        "json_flow",
        setup_for("json_ns", "config.json"),
        [
            S("get_ns"),
            S("update_ns", updates={"trusted_hosts": ["j.example"]}),
            S("set_ns", config={"blocked_ips": ["8.8.8.8"]}),
            S("get_ns"),
            S("set", key="web_ui.port", value=1),
            S("fire_timer"),
            S("get_ns"),
        ],
    )
    add(
        "json_without_ns",
        setup_for("json_small", "config.json"),
        [
            S("get_ns"),
            S("update_ns", updates={"trusted_hosts": ["j.example"]}),
            S("reload"),
            S("get_ns"),
        ],
    )
    add(
        "json_missing_file",
        {"config": "config.json"},
        [
            S("delete_file", path="config.json"),
            S("update_ns", updates={"trusted_hosts": ["j.example"]}),
            S("get_ns"),
        ],
    )
    add(
        "json_array_file",
        setup_for("json_array", "config.json"),
        [S("get_ns"), S("update_ns", updates={"trusted_hosts": ["j.example"]})],
    )
    add(
        "json_duplicate_lists",
        setup_for("json_dup_lists", "config.json"),
        [S("get_ns"), S("update_ns", updates={"trusted_hosts": ["j.example"]})],
    )
    add(
        "last_good_survives_cache_reset",
        custom,
        [
            S("get_ns"),
            S("reload"),
            S("write_file", path="config.toml", corpus="bad_toml"),
            S("get_ns"),
            S("poll"),
            S("get_ns"),
        ],
    )
    return out


def io_scenarios() -> list[dict[str, Any]]:
    out = []

    def add(name: str, setup: dict[str, Any], steps: list[dict[str, Any]]) -> None:
        out.append({"id": f"io_{name}", "setup": setup, "steps": steps})

    template = setup_for("template")
    add(
        "export",
        setup_for("ns_custom"),
        [
            S("export"),
            S("export", include_ns=True),
            S("advance", seconds=3661),
            S("export"),
        ],
    )
    add(
        "backup_default_path",
        setup_for("ns_custom"),
        [
            S("backup"),
            S("backup"),
            S("set", key="web_ui.port", value=1),
            S("backup"),
        ],
    )
    add(
        "backup_tightens_old_file",
        {
            "files": {
                "config.toml": {"corpus": "minimal"},
                "old.backup": {"text": "x", "mode": 0o644},
            }
        },
        [S("backup", path="old.backup"), S("backup", path="nested/dir/b.json")],
    )
    add(
        "backup_target_is_directory",
        {"files": {"config.toml": {"corpus": "minimal"}, "d/keep": {"text": "x"}}},
        [S("backup", path="d")],
    )
    imports = [
        (
            "merge_wrapped",
            {"config": {"web_ui": {"port": 1234}, "custom": {"a": 1}}},
            {},
        ),
        ("merge_plain", {"web_ui": {"port": 1235}, "new": {"b": [1]}}, {}),
        ("replace_wrapped", {"config": {"web_ui": {"port": 1236}}}, {"merge": False}),
        ("replace_plain", {"notification": {"enabled": False}}, {"merge": False}),
        ("no_save", {"web_ui": {"port": 1237}}, {"save": False}),
        (
            "replace_no_save",
            {"web_ui": {"port": 1237}},
            {"save": False, "merge": False},
        ),
        (
            "ns_top_level",
            {
                "config": {"web_ui": {"port": 1}},
                "network_security": {"blocked_ips": ["7.7.7.7"]},
            },
            {},
        ),
        (
            "ns_in_config",
            {"config": {"network_security": {"blocked_ips": ["7.7.7.8"]}}},
            {},
        ),
        ("ns_plain", {"network_security": {"trusted_hosts": ["i.example"]}}, {}),
        (
            "ns_top_level_beats_inner",
            {
                "config": {"network_security": {"blocked_ips": ["1.1.1.1"]}},
                "network_security": {"blocked_ips": ["2.2.2.2"]},
            },
            {},
        ),
        ("ns_not_dict", {"network_security": 5, "web_ui": {"port": 3}}, {}),
        ("ns_invalid_list", {"network_security": {"blocked_ips": "bad"}}, {}),
        (
            "ns_no_save",
            {"network_security": {"blocked_ips": ["3.3.3.3"]}},
            {"save": False},
        ),
        ("config_not_dict", {"config": 5}, {}),
        ("config_null", {"config": None}, {}),
        ("empty_dict", {}, {}),
        ("not_dict_list", [1, 2], {}),
        ("not_dict_text", "text", {}),
        ("not_dict_null", None, {}),
        (
            "deep_merge",
            {
                "web_ui": {"port": 2, "extra": {"k": 1}},
                "feedback": {"skill_dirs": ["x"]},
            },
            {},
        ),
        ("scalar_over_table", {"web_ui": 5}, {}),
        ("table_over_scalar", {"custom": {"x": 1}, "web_ui": {"host": {"a": 1}}}, {}),
    ]
    for name, data, flags in imports:
        add(
            f"import_{name}",
            setup_for("ns_custom"),
            [
                S("register", name="a"),
                S("import", data=data, **flags),
                S("get_section", section="web_ui"),
                S("get_ns"),
                S("fire_timer"),
                S("force_save"),
                S("reload"),
                S("get_section", section="web_ui"),
            ],
        )
    add(
        "import_over_invalid_file",
        setup_for("bad_toml"),
        [
            S("import", data={"web_ui": {"port": 4}}),
            S("fire_timer"),
            S("import", data={"network_security": {"trusted_hosts": ["x.example"]}}),
        ],
    )
    add(
        "import_json_file",
        setup_for("json_ns", "config.json"),
        [
            S(
                "import",
                data={"web_ui": {"port": 4}, "network_security": {"blocked_ips": []}},
            ),
            S("fire_timer"),
            S("get_ns"),
        ],
    )
    backup_text = dumps(
        {
            "exported_at": "x",
            "version": "1.0",
            "config": {"web_ui": {"port": 4321}, "custom": {"restored": True}},
            "network_security": {"blocked_ips": ["4.4.4.4"]},
        }
    )
    restores = [
        ("wrapped_with_ns", backup_text),
        (
            "wrapped_no_ns",
            dumps({"config": {"web_ui": {"port": 4322}}}),
        ),
        (
            "plain",
            dumps({"web_ui": {"port": 4323}, "notification": {"enabled": False}}),
        ),
        (
            "plain_with_ns",
            dumps({"network_security": {"trusted_hosts": ["r.example"]}}),
        ),
        (
            "ns_not_dict",
            dumps({"config": {"web_ui": {"port": 5}}, "network_security": 7}),
        ),
        ("config_not_dict", dumps({"config": 5})),
        ("not_dict", "[1, 2]"),
        ("invalid_json", "{"),
        ("empty_file", ""),
        ("null_value", dumps({"config": {"custom": {"x": None}}})),
        ("bom", "\ufeff" + dumps({"web_ui": {"port": 4324}})),
        (
            "big_ints",
            '{"web_ui": {"port": 4325}, "custom": {"big": 4611686018427387904}}',
        ),
    ]
    for name, text in restores:
        add(
            f"restore_{name}",
            setup_for("ns_custom"),
            [
                S("register", name="a"),
                S("write_file", path="b.json", text=text),
                S("restore", path="b.json"),
                S("get_section", section="web_ui"),
                S("get_ns"),
                S("get", key="custom"),
                S("reload"),
            ],
        )
    add(
        "restore_missing_file",
        template,
        [S("restore", path="nope.json"), S("get_section", section="web_ui")],
    )
    add(
        "restore_is_directory",
        {"files": {"config.toml": {"corpus": "minimal"}, "d/keep": {"text": "x"}}},
        [S("restore", path="d")],
    )
    add(
        "restore_into_json",
        setup_for("json_ns", "config.json"),
        [
            S("write_file", path="b.json", text=backup_text),
            S("restore", path="b.json"),
            S("get_section", section="web_ui"),
            S("get_ns"),
        ],
    )
    add(
        "restore_into_missing_parent",
        {"config": "deep/er/config.toml", "files": {"b.json": {"text": backup_text}}},
        [S("restore", path="b.json"), S("get_section", section="web_ui")],
    )
    add(
        "round_trip",
        setup_for("ns_custom"),
        [
            S("set", key="web_ui.port", value=2222),
            S("backup", path="r.json"),
            S("set", key="web_ui.port", value=3333),
            S("fire_timer"),
            S("restore", path="r.json"),
            S("get", key="web_ui.port"),
            S("get_ns"),
            S("reload"),
            S("get", key="web_ui.port"),
        ],
    )
    add(
        "restore_clears_pending",
        template,
        [
            S("backup", path="r.json"),
            S("set", key="web_ui.port", value=3333),
            S("restore", path="r.json"),
            S("fire_timer"),
            S("get", key="web_ui.port"),
        ],
    )
    return out


def watcher_scenarios() -> list[dict[str, Any]]:
    out = []

    def add(name: str, setup: dict[str, Any], steps: list[dict[str, Any]]) -> None:
        out.append({"id": f"watch_{name}", "setup": setup, "steps": steps})

    template = setup_for("template")
    edit = S("edit_file", path="config.toml", find="port = 8080", replace="port = 7001")
    add(
        "poll_sees_edit_once",
        template,
        [
            S("register", name="a"),
            S("poll"),
            edit,
            S("poll"),
            S("poll"),
            S("get", key="web_ui.port"),
        ],
    )
    add(
        "poll_after_touch_only",
        template,
        [
            S("register", name="a"),
            S("touch", path="config.toml"),
            S("poll"),
            S("poll"),
        ],
    )
    add(
        "poll_after_delete",
        template,
        [
            S("register", name="a"),
            S("delete_file", path="config.toml"),
            S("poll"),
            S("write_file", path="config.toml", corpus="minimal"),
            S("poll"),
            S("get", key="web_ui.port"),
        ],
    )
    add(
        "poll_to_broken_and_back",
        template,
        [
            S("register", name="a"),
            S("write_file", path="config.toml", corpus="bad_toml"),
            S("poll"),
            S("get", key="web_ui.port"),
            S("set", key="web_ui.port", value=5),
            S("fire_timer"),
            S("write_file", path="config.toml", corpus="minimal"),
            S("poll"),
            S("get_section", section="notification"),
        ],
    )
    add(
        "poll_cancels_pending_save",
        template,
        [
            S("set", key="web_ui.port", value=5),
            edit,
            S("poll"),
            S("fire_timer"),
            S("get", key="web_ui.port"),
        ],
    )
    add(
        "poll_ignores_bad_callback",
        template,
        [
            S("register", name="bad"),
            S("register", name="b"),
            edit,
            S("poll"),
        ],
    )
    add(
        "poll_own_write_not_noticed",
        template,
        [
            S("set", key="web_ui.port", value=5),
            S("fire_timer"),
            S("poll"),
            S("update_ns", updates={"trusted_hosts": ["w.example"]}),
            S("poll"),
        ],
    )
    add(
        "start_unchanged",
        template,
        [
            S("register", name="a"),
            S("start_watcher"),
            S("start_watcher", interval=9.0),
            S("poll"),
            S("stop_watcher"),
            S("stop_watcher"),
            S("start_watcher"),
        ],
    )
    add(
        "start_after_change_reloads",
        template,
        [
            S("register", name="a"),
            edit,
            S("start_watcher"),
            S("get", key="web_ui.port"),
            S("poll"),
        ],
    )
    add(
        "start_with_unseen_mtime",
        {},
        [
            S("delete_file", path="config.toml"),
            S("reload"),
            S("write_file", path="config.toml", corpus="minimal"),
            S("start_watcher"),
            S("poll"),
        ],
    )
    add(
        "start_without_file",
        {"config": "config.toml"},
        [
            S("delete_file", path="config.toml"),
            S("start_watcher"),
            S("write_file", path="config.toml", corpus="minimal"),
            S("poll"),
            S("get_section", section="notification"),
        ],
    )
    add(
        "shutdown_stops_watcher",
        template,
        [S("start_watcher"), S("set", key="web_ui.port", value=5), S("shutdown")],
    )
    add(
        "migrated_file_is_watched",
        {"files": {"legacy.json": {"corpus": "json_small"}}, "env": "legacy.json"},
        [
            S("register", name="a"),
            S("poll"),
            S(
                "edit_file",
                path="legacy.toml",
                find="port = 9001",
                replace="port = 9005",
            ),
            S("poll"),
            S("get", key="web_ui.port"),
        ],
    )
    return out


# Random scenarios.

POOL: list[Any] = [
    None,
    True,
    False,
    0,
    1,
    -1,
    2,
    3,
    5,
    10,
    11,
    60,
    100,
    101,
    240,
    601,
    3600,
    65535,
    65536,
    2**31,
    2**53,
    0.0,
    0.5,
    1.5,
    -1.5,
    59.9,
    1e10,
    "",
    " ",
    "0",
    "1",
    "7.9",
    " 7 ",
    "abc",
    "true",
    "True",
    "no",
    "yes",
    "auto",
    "default",
    "x" * 5,
    "x" * 300,
    "😀",
    [],
    [0],
    ["a"],
    ["a", "b"],
    ["auto"],
    ["127.0.0.1"],
    ["10.0.0.0/8", "::1/128"],
    {},
    {"a": 1},
    *tricky_strings(61, 10, 12),
]

EXTRA_KEYS = [
    "custom.a",
    "custom.b.c",
    "extra",
    "notification.extra",
    "web_ui.sub.deep",
    "feedback.resubmit_followups",
    "a.b.c.d",
]

NS_KEYS = [f"network_security.{field}" for field in FIELDS["network_security"]]

TOML_EDITS = [
    ("enabled = true", "enabled = false"),
    ("enabled = false", "enabled = true"),
    ("port = 8080", "port = 7999"),
    ("sound_volume = 80", "sound_volume = 12"),
    ("# ", "## "),
    ("[feedback]", "[feedback]\nextra = 1"),
    ("[web_ui]", "[web_ui]\nnovel = 'x'"),
    ("\n", "\r\n"),
    ('"', "'"),
    ("host = ", "host = 5 #"),
]
JSON_EDITS = [
    ('"enabled": true', '"enabled": false'),
    ('"enabled": false', '"enabled": true'),
    ('"port": 9001', '"port": 1'),
    ('"port": 9002', '"port": 2'),
    ("{", '{"added": 1,'),
    ("}", ",}"),
    ('"x": 1', '"x": 2'),
]


def random_value(rng: random.Random) -> Any:
    return rng.choice(POOL)


def random_key(rng: random.Random, allow_ns: bool) -> str:
    roll = rng.random()
    if roll < 0.7:
        section = rng.choice([s for s in SECTIONS if s != "network_security"])
        return f"{section}.{rng.choice(FIELDS[section])}"
    if roll < 0.9 or not allow_ns:
        return rng.choice(EXTRA_KEYS)
    return rng.choice(NS_KEYS)


def random_ns_updates(rng: random.Random, lists: list[Any]) -> dict[str, Any]:
    updates: dict[str, Any] = {}
    for _ in range(rng.randint(0, 3)):
        field = rng.choice(
            [*FIELDS["network_security"], "enable_access_control", "unknown_field"]
        )
        if field in ("allowed_networks", "blocked_ips", "trusted_hosts"):
            updates[field] = rng.choice(lists)
        elif field == "bind_interface":
            updates[field] = rng.choice(
                ["127.0.0.1", "0.0.0.0", "::", "::1", "localhost", "nonsense", 5]
            )
        else:
            updates[field] = rng.choice(
                [*JSON_VALUES, True, False, 3, "token-" + "q" * 16]
            )
    return updates


def random_import_data(rng: random.Random) -> Any:
    def section_part() -> dict[str, Any]:
        out: dict[str, Any] = {}
        for _ in range(rng.randint(0, 3)):
            section = rng.choice([*SECTIONS[:2], *SECTIONS[3:], "custom"])
            fields = {
                rng.choice([*FIELDS.get(section, ["a", "b"]), "zzz"]): random_value(rng)
                for _ in range(rng.randint(0, 3))
            }
            out[section] = fields
        return out

    shape = rng.randint(0, 6)
    if shape == 0:
        return section_part()
    if shape == 1:
        return {"config": section_part()}
    if shape == 2:
        return {
            "config": section_part(),
            "network_security": {"trusted_hosts": [f"h{rng.randint(0, 9)}.example"]},
        }
    if shape == 3:
        return {
            "config": {
                **section_part(),
                "network_security": {"blocked_ips": [f"1.1.1.{rng.randint(0, 9)}"]},
            }
        }
    if shape == 4:
        return rng.choice([[1], "x", 5, None, {"config": 3}, {"config": None}])
    if shape == 5:
        return {**section_part(), "network_security": rng.choice([5, "x", {}, None])}
    return {}


def random_scenarios(count: int, seed: int) -> list[dict[str, Any]]:
    rng = random.Random(seed)
    lists = lists_of_ips(seed, 40, ip_texts(seed, 80))
    toml_bases = [
        "template",
        "template",
        "minimal",
        "comments",
        "ns_custom",
        "template_crlf",
        "empty",
        "legacy",
        None,
        None,
    ]
    json_bases = ["json_small", "json_ns", "json_ns_first", None]
    out = []
    for number in range(count):
        roll = rng.random()
        if roll < 0.65:
            style = "toml"
            base = rng.choice(toml_bases)
            setup = setup_for(base)
        elif roll < 0.93:
            style = "json"
            base = rng.choice(json_bases)
            setup = setup_for(base, "config.json")
        else:
            style = "migrate"
            base = rng.choice(["json_small", "jsonc_full", "json_ns"])
            file = "legacy.jsonc" if base == "jsonc_full" else "legacy.json"
            setup = {"files": {file: {"corpus": base}}, "env": file}
        file_name = {"toml": "config.toml", "json": "config.json"}.get(
            style, "legacy.toml"
        )
        edits = JSON_EDITS if style == "json" else TOML_EDITS
        steps: list[dict[str, Any]] = []
        for _ in range(rng.randint(5, 14)):
            roll = rng.random()
            if roll < 0.22:
                steps.append(
                    S(
                        "set",
                        key=random_key(rng, True),
                        value=random_value(rng),
                        save=rng.random() < 0.8,
                    )
                )
            elif roll < 0.30:
                updates = {
                    random_key(rng, False): random_value(rng)
                    for _ in range(rng.randint(0, 3))
                }
                steps.append(S("update", updates=updates, save=rng.random() < 0.8))
            elif roll < 0.40:
                section = rng.choice([*SECTIONS[:2], *SECTIONS[3:], "custom"])
                updates = {
                    rng.choice([*FIELDS.get(section, ["a", "b"]), "zzz"]): random_value(
                        rng
                    )
                    for _ in range(rng.randint(0, 3))
                }
                steps.append(
                    S(
                        "update_section",
                        section=section,
                        updates=updates,
                        save=rng.random() < 0.8,
                    )
                )
            elif roll < 0.47:
                steps.append(
                    S(
                        "get_section",
                        section=rng.choice([*SECTIONS, "custom", "web_ui.sub"]),
                    )
                )
            elif roll < 0.52:
                steps.append(
                    S("get", key=random_key(rng, True), default=random_value(rng))
                )
            elif roll < 0.64:
                steps.append(S("fire_timer"))
            elif roll < 0.67:
                steps.append(S("reload"))
            elif roll < 0.70:
                steps.append(S("force_save"))
            elif roll < 0.72:
                steps.append(S("shutdown"))
            elif roll < 0.78:
                name = file_name
                choice = rng.random()
                if choice < 0.6:
                    find, replace = rng.choice(edits)
                    steps.append(S("edit_file", path=name, find=find, replace=replace))
                elif choice < 0.75:
                    pool = (
                        ["json_small", "json_ns", "json_invalid", "json_array", "empty"]
                        if style == "json"
                        else [
                            "template",
                            "minimal",
                            "bad_toml",
                            "ns_custom",
                            "empty",
                            "comments",
                        ]
                    )
                    steps.append(S("write_file", path=name, corpus=rng.choice(pool)))
                elif choice < 0.9:
                    steps.append(S("touch", path=name))
                else:
                    steps.append(S("delete_file", path=name))
            elif roll < 0.82:
                steps.append(S("poll"))
            elif roll < 0.84:
                steps.append(S(rng.choice(["start_watcher", "stop_watcher"])))
            elif roll < 0.87:
                name = rng.choice(["a", "b", "bad"])
                steps.append(S(rng.choice(["register", "unregister"]), name=name))
            elif roll < 0.89:
                steps.append(S("get_ns"))
            elif roll < 0.92:
                steps.append(
                    S(
                        "update_ns",
                        updates=random_ns_updates(rng, lists),
                        save=rng.random() < 0.8,
                        trigger=rng.random() < 0.8,
                    )
                )
            elif roll < 0.93:
                steps.append(
                    S(
                        "set_ns",
                        config={
                            "blocked_ips": rng.choice(lists),
                            "allowed_networks": rng.choice(lists),
                        },
                        save=rng.random() < 0.8,
                    )
                )
            elif roll < 0.95:
                steps.append(S("advance", seconds=rng.choice([1, 5, 11, 29, 31, 100])))
            elif roll < 0.97:
                steps.append(S("export", include_ns=rng.random() < 0.5))
            elif roll < 0.985:
                steps.append(
                    S(
                        "import",
                        data=random_import_data(rng),
                        merge=rng.random() < 0.7,
                        save=rng.random() < 0.8,
                    )
                )
            elif roll < 0.993:
                steps.append(S("backup", path="r.json"))
            else:
                steps.append(S("restore", path="r.json"))
        out.append({"id": f"random_{number:03d}", "setup": setup, "steps": steps})
    return out


def all_scenarios() -> list[dict[str, Any]]:
    scenarios = [
        *startup_scenarios(),
        *migration_scenarios(),
        *section_scenarios(),
        *semantic_scenarios(),
        *netsec_scenarios(),
        *io_scenarios(),
        *watcher_scenarios(),
        *random_scenarios(260, 71),
    ]
    ids = [scenario["id"] for scenario in scenarios]
    assert len(ids) == len(set(ids)), "scenario ids must be unique"
    return scenarios


def explain(
    scenarios: list[dict[str, Any]], corpus: dict, name: str, index: int
) -> None:
    scenario = next(item for item in scenarios if item["id"] == name)

    def show(position: int, driver: Driver, record: dict[str, Any]) -> None:
        if position != index:
            return
        print(json.dumps(scenario["steps"][position - 1] if position else "open"))
        print(json.dumps(record, indent=1, ensure_ascii=False))
        for path in sorted(driver.root.rglob("*")):
            if path.is_file():
                print(f"--- {driver.relative(path)}")
                print(path.read_bytes().decode("utf-8", "replace"))
        print("--- config in memory")
        print(dumps(driver.manager().get_all()))

    run_scenario(corpus, scenario, show)


def main() -> None:
    corpus = corpus_files()
    scenarios = all_scenarios()
    if len(sys.argv) == 4 and sys.argv[1] == "--explain":
        explain(scenarios, corpus, sys.argv[2], int(sys.argv[3]))
        return
    for scenario in scenarios:
        scenario["out"] = run_scenario(corpus, scenario)
    write_vectors("config_manager", {"corpus": corpus, "scenarios": scenarios})


main()
