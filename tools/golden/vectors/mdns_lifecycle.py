"""Record vectors for publishing, withdrawing and refreshing the mDNS record (`MdnsMixin`).

Each scenario is plain data: a host, the settings, a network, a queue of scripts for the
`Zeroconf` objects that will be built, and a list of steps. The recorder runs the steps through
the real `MdnsMixin` with a fake `Zeroconf`, a scripted network and a logger that records. It
keeps one ordered list of everything that happened: each call to `Zeroconf` (with the exact
record that was registered), each log line, each printed line, and the state after each step.
The scenarios are the ones of `tests/test_mdns_follows_the_network.py`, then random walks.
"""

from __future__ import annotations

import random
import sys
import threading
from contextlib import ExitStack
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))

from _util import isolate_config, write_vectors

isolate_config()

import zeroconf  # noqa: E402
from _mdns import Lines, Net, card, record_json  # noqa: E402

from ai_intervention_agent import web_ui_mdns  # noqa: E402
from ai_intervention_agent.web_ui_mdns import MdnsMixin  # noqa: E402

QUIET = 6

HOME = ([card("lo0", "127.0.0.1"), card("en0", "192.168.1.10")], "192.168.1.10")
OFFICE = ([card("eth0", "10.20.30.40")], "10.20.30.40")
BOTH = ([card("en0", "192.168.1.10"), card("eth0", "10.20.30.40")], "192.168.1.10")
OFFLINE: tuple[list[dict[str, Any]], str | None] = ([], None)
VPN_ONLY = ([card("utun3", "198.18.0.1")], "198.18.0.1")
BRIDGE_ONLY = ([card("docker0", "172.17.0.1")], "172.17.0.1")
WIFI_DOWN = ([card("en0", "192.168.1.10", isup=False)], None)
CAFE = ([card("wlan0", "172.20.1.7")], "172.20.1.7")
NETWORKS = [HOME, OFFICE, BOTH, OFFLINE, VPN_ONLY, BRIDGE_ONLY, WIFI_DOWN, CAFE]

DEFAULT_SETTINGS = {
    "enabled": True,
    "hostname": "ai.local",
    "service_name": "AI Intervention Agent",
}


def network(pair: tuple[list[dict[str, Any]], str | None]) -> dict[str, Any]:
    return {"cards": pair[0], "route": pair[1]}


def script(
    *,
    open_error: str | None = None,
    register: Any = "ok",
    unregister_error: str | None = None,
    close_error: str | None = None,
) -> dict[str, Any]:
    """How one `Zeroconf` object behaves. `register` is `ok`, `name_taken` or `{"fail": text}`."""
    return {
        "open_error": open_error,
        "register": register,
        "unregister_error": unregister_error,
        "close_error": close_error,
    }


def snapshot_json(value: Any) -> dict[str, Any] | None:
    if value is None:
        return None
    return {"publish_ip": value.publish_ip, "addresses": list(value.addresses)}


class Host(MdnsMixin):
    """The part of `WebFeedbackUI` that the mDNS mixin reads and writes."""

    def __init__(self, host: str, port: int) -> None:
        self.host = host
        self.port = port
        self._mdns_zeroconf = None
        self._mdns_service_info = None
        self._mdns_hostname = None
        self._mdns_publish_ip = None
        self._mdns_thread = None


class Scenario:
    """One run: the world that the steps change, and the list of what happened."""

    def __init__(self, spec: dict[str, Any]) -> None:
        self.spec = spec
        self.timeline: list[list[Any]] = []
        self.net = Net(spec["network"]["cards"], spec["network"]["route"])
        self.settings: dict[str, Any] = dict(spec["settings"])
        self.settings_error: str | None = None
        self.config_file: str | None = spec["config_file"]
        self.queue: list[dict[str, Any]] = list(spec["zeroconf"])
        self.host = Host(spec["host"], spec["port"])

    def add(self, *event: Any) -> None:
        self.timeline.append(list(event))

    # The fakes that the baseline sees.

    def get_section(self, name: str) -> dict[str, Any]:
        assert name == "mdns", name
        if self.settings_error is not None:
            raise RuntimeError(self.settings_error)
        return dict(self.settings)

    def get_config(self) -> Any:
        """The config manager. Without a config file it has no `config_file`, so that reading
        the path fails, as it does when the manager cannot be built."""
        return SimpleNamespace(
            get_section=self.get_section,
            **(
                {"config_file": self.config_file}
                if self.config_file is not None
                else {}
            ),
        )

    def new_zeroconf(self, *_args: Any, **_kwargs: Any) -> Any:
        scripted = self.queue.pop(0) if self.queue else script()
        self.add("zc", "new")
        if scripted["open_error"] is not None:
            raise OSError(scripted["open_error"])
        scenario = self

        class Instance:
            def register_service(self, info: Any) -> None:
                scenario.add("zc", "register", record_json(info))
                how = scripted["register"]
                if how == "name_taken":
                    raise zeroconf.NonUniqueNameException("taken")
                if how != "ok":
                    raise RuntimeError(how["fail"])

            def unregister_service(self, info: Any) -> None:
                scenario.add("zc", "unregister", record_json(info))
                if scripted["unregister_error"] is not None:
                    raise OSError(scripted["unregister_error"])

            def close(self) -> None:
                scenario.add("zc", "close")
                if scripted["close_error"] is not None:
                    raise OSError(scripted["close_error"])

        return Instance()

    def state(self, result: str | None) -> dict[str, Any]:
        host = self.host
        kind, basis = host._mdns_phase()
        return {
            "result": result,
            "phase": [kind, snapshot_json(basis)],
            "active": host._mdns_zeroconf is not None,
            "hostname": host._mdns_hostname,
            "publish_ip": host._mdns_publish_ip,
            "published_from": snapshot_json(host._mdns_published_from),
            "failed_on": snapshot_json(host._mdns_failed_on),
            "failures": host._mdns_failures,
        }

    def step(self, step: dict[str, Any]) -> str | None:
        host = self.host
        if "publish" in step:
            return host._publish_mdns()
        if "publish_with" in step:
            return host._publish_mdns(dict(step["publish_with"]))
        if "refresh" in step:
            return host._refresh_mdns(step["refresh"])
        if "teardown" in step:
            host._teardown_mdns()
        elif "shut_down" in step:
            host._stop_mdns()
        elif "stop_flag" in step:
            if step["stop_flag"]:
                host._mdns_stop = threading.Event()
                host._mdns_stop.set()
            else:
                host._mdns_stop = None
        elif "network" in step:
            self.net.cards = step["network"]["cards"]
            self.net.route = step["network"]["route"]
        elif "listing_fails" in step:
            self.net.fail_from = 1 if step["listing_fails"] else None
            self.net.reads = 0
        elif "zeroconf" in step:
            self.queue.append(step["zeroconf"])
        elif "settings" in step:
            self.settings = dict(step["settings"])
        elif "settings_error" in step:
            self.settings_error = step["settings_error"]
        elif "config_file" in step:
            self.config_file = step["config_file"]
        else:
            raise AssertionError(step)
        return None

    def run(self) -> list[list[Any]]:
        def say(level: str, text: str) -> None:
            self.add("log", level, text)

        def printed(*args: Any, **_kwargs: Any) -> None:
            self.add("print", " ".join(str(arg) for arg in args))

        with ExitStack() as stack:
            stack.enter_context(self.net.installed())
            stack.enter_context(patch.object(web_ui_mdns, "logger", Lines(say)))
            stack.enter_context(
                patch.object(web_ui_mdns, "print", printed, create=True)
            )
            stack.enter_context(
                patch.object(web_ui_mdns, "get_config", self.get_config)
            )
            stack.enter_context(patch.object(zeroconf, "Zeroconf", self.new_zeroconf))
            for index, step in enumerate(self.spec["steps"]):
                self.add("step", index)
                result = self.step(step)
                self.add("state", self.state(result))
        return self.timeline


def scenario(
    name: str,
    steps: list[dict[str, Any]],
    *,
    host: str = "0.0.0.0",
    port: int = 8081,
    settings: dict[str, Any] | None = None,
    config_file: str | None = None,
    net: tuple[list[dict[str, Any]], str | None] = HOME,
    zeroconf_queue: list[dict[str, Any]] | None = None,
) -> dict[str, Any]:
    return {
        "name": name,
        "host": host,
        "port": port,
        "settings": DEFAULT_SETTINGS if settings is None else settings,
        "config_file": config_file,
        "network": network(net),
        "zeroconf": zeroconf_queue or [],
        "steps": steps,
    }


PUBLISH: dict[str, Any] = {"publish": None}
TEARDOWN: dict[str, Any] = {"teardown": None}
SHUT_DOWN: dict[str, Any] = {"shut_down": None}


def refresh(reason: str) -> dict[str, Any]:
    return {"refresh": reason}


def move(net: tuple[list[dict[str, Any]], str | None]) -> dict[str, Any]:
    return {"network": network(net)}


def next_zeroconf(**kwargs: Any) -> dict[str, Any]:
    return {"zeroconf": script(**kwargs)}


def many(step: dict[str, Any], count: int) -> list[dict[str, Any]]:
    return [step] * count


def scenarios() -> list[dict[str, Any]]:
    fails_to_start = script(open_error="Address already in use")
    refused = script(register={"fail": "the socket is gone"})
    taken = script(register="name_taken")
    out: list[dict[str, Any]] = []

    out.append(scenario("first publish", [PUBLISH]))
    out.append(scenario("publish twice", [PUBLISH, PUBLISH]))
    out.append(
        scenario(
            "a refresh withdraws first", [PUBLISH, move(OFFICE), refresh("network")]
        )
    )
    out.append(
        scenario(
            "a refresh keeps the first settings",
            [
                PUBLISH,
                {
                    "settings": {
                        "hostname": "second.local",
                        "service_name": "Second",
                        "enabled": False,
                    }
                },
                move(OFFICE),
                refresh("network"),
            ],
            settings={
                "enabled": True,
                "hostname": "first.local",
                "service_name": "First name",
            },
        )
    )
    out.append(
        scenario(
            "a new start reads the settings again",
            [
                PUBLISH,
                TEARDOWN,
                {"settings": {"enabled": True, "hostname": "second.local"}},
                PUBLISH,
            ],
            settings={"enabled": True, "hostname": "first.local"},
        )
    )
    out.append(
        scenario(
            "a refresh without a network", [PUBLISH, move(OFFLINE), refresh("network")]
        )
    )
    out.append(
        scenario(
            "the network returns",
            [PUBLISH, move(OFFLINE), refresh("network"), move(HOME), refresh("retry")],
        )
    )
    out.append(
        scenario("zeroconf cannot start", [PUBLISH], zeroconf_queue=[fails_to_start])
    )
    out.append(scenario("registration refused", [PUBLISH], zeroconf_queue=[refused]))
    out.append(
        scenario("a name taken, no config file", [PUBLISH], zeroconf_queue=[taken])
    )
    out.append(
        scenario(
            "a name taken, with the config file",
            [PUBLISH],
            zeroconf_queue=[taken],
            config_file="/home/me/.config/ai-intervention-agent/config.toml",
        )
    )
    out.append(
        scenario(
            "a name taken, empty config path",
            [PUBLISH],
            zeroconf_queue=[taken],
            config_file="",
        )
    )
    out.append(
        scenario(
            "a name taken and a close that raises",
            [PUBLISH],
            zeroconf_queue=[
                script(register="name_taken", close_error="socket already closed")
            ],
        )
    )
    out.append(
        scenario(
            "a refusal and a close that raises",
            [PUBLISH],
            zeroconf_queue=[script(register={"fail": "refused"}, close_error="bad fd")],
        )
    )
    out.append(
        scenario(
            "success after a failure",
            [PUBLISH, PUBLISH],
            zeroconf_queue=[fails_to_start],
        )
    )
    out.append(scenario("no address at start", [PUBLISH], net=OFFLINE))
    out.append(scenario("only a tunnel", [PUBLISH], net=VPN_ONLY))
    out.append(scenario("only a bridge", [PUBLISH], net=BRIDGE_ONLY))
    out.append(scenario("a card that is down", [PUBLISH], net=WIFI_DOWN))
    out.append(
        scenario(
            "the listing cannot be read",
            [{"listing_fails": True}, PUBLISH, {"listing_fails": False}, PUBLISH],
        )
    )
    for label, value in [
        ("switched off", False),
        ("off as text", "off"),
        ("auto", "auto"),
        ("on as text", "on"),
        ("a number", 0),
        ("a list", []),
        ("missing", None),
    ]:
        settings = {"hostname": "ai.local"}
        if value is not None:
            settings["enabled"] = value
        out.append(scenario(f"enabled is {label}", [PUBLISH], settings=settings))
    for label, name in [
        ("too long", "x" * 64),
        ("a tab", "tab\tname"),
        ("a null character", "a\x00b"),
        ("padded", "  padded  "),
        ("blank", "   "),
        ("a number", 5),
        ("with dots", "a.b.c"),
        ("a sub marker", "a._sub"),
        ("multibyte at the limit", "\u00e9" * 31 + "a"),
        ("multibyte over the limit", "\u00e9" * 32),
        ("emoji", "\U0001f600" * 15),
    ]:
        out.append(
            scenario(
                f"service name {label}",
                [PUBLISH],
                settings={"enabled": True, "service_name": name},
            )
        )
    for label, hostname in [
        ("missing", None),
        ("blank", ""),
        ("short", "mac"),
        ("loud", "MAC.LOCAL "),
        ("dotted", "box.example.com"),
        ("a number", 5),
        ("long", "h" * 250),
    ]:
        settings: dict[str, Any] = {"enabled": True}
        if hostname is not None:
            settings["hostname"] = hostname
        out.append(scenario(f"hostname {label}", [PUBLISH], settings=settings))
    for host in [
        "127.0.0.1",
        "localhost",
        "::1",
        "::",
        "192.168.1.77",
        "10.20.30.40",
        "169.254.1.1",
        "LOCALHOST",
        "",
    ]:
        out.append(scenario(f"bound to {host or 'nothing'}", [PUBLISH], host=host))
    out.append(scenario("a custom port", [PUBLISH], port=18081))
    out.append(scenario("port zero", [PUBLISH], port=0))
    out.append(
        scenario(
            "a publish after the stop",
            [{"stop_flag": True}, PUBLISH],
        )
    )
    out.append(
        scenario(
            "a stop that is not set",
            [{"stop_flag": True}, {"stop_flag": False}, PUBLISH],
        )
    )
    out.append(scenario("withdrawing nothing", [TEARDOWN]))
    out.append(
        scenario(
            "withdrawing survives raises",
            [PUBLISH, TEARDOWN],
            zeroconf_queue=[
                script(unregister_error="no route", close_error="no route")
            ],
        )
    )
    out.append(
        scenario(
            "a refresh after a withdraw that raised",
            [PUBLISH, move(OFFICE), refresh("network")],
            zeroconf_queue=[script(unregister_error="gone")],
        )
    )
    out.append(scenario("a refresh with nothing published", [refresh("network")]))
    out.append(scenario("a retry that succeeds", [refresh("retry")]))
    out.append(scenario("a wake", [PUBLISH, refresh("wake")]))
    out.append(
        scenario("a wake with a loopback host", [refresh("wake")], host="127.0.0.1")
    )
    out.append(
        scenario(
            "a publish with given settings",
            [{"publish_with": {"enabled": True, "hostname": "given.local"}}, PUBLISH],
            settings={"enabled": True, "hostname": "read.local"},
        )
    )
    out.append(
        scenario(
            "given settings that switch it off",
            [{"publish_with": {"enabled": False}}, PUBLISH],
        )
    )
    out.append(
        scenario(
            "a refresh that was never given settings",
            [
                {"publish_with": {"enabled": True, "hostname": "given.local"}},
                refresh("network"),
            ],
            settings={"enabled": True, "hostname": "read.local"},
        )
    )
    out.append(
        scenario(
            "the settings cannot be read",
            [{"settings_error": "disk on fire"}, PUBLISH],
        )
    )
    out.append(
        scenario(
            "the settings cannot be read on a loopback host",
            [{"settings_error": "disk on fire"}, PUBLISH],
            host="127.0.0.1",
        )
    )
    out.append(
        scenario(
            "the settings come back",
            [
                {"settings_error": "disk on fire"},
                PUBLISH,
                TEARDOWN,
                {"settings_error": None},
                PUBLISH,
            ],
        )
    )

    # The log does not fill up: the first failures say why, the later ones write one debug line.
    for label, queue_script in [
        ("zeroconf cannot start", fails_to_start),
        ("registration refused", refused),
        ("name taken", taken),
    ]:
        out.append(
            scenario(
                f"quiet after {QUIET} failures: {label}",
                [
                    step
                    for _ in range(QUIET + 3)
                    for step in ({"zeroconf": queue_script}, PUBLISH)
                ],
                config_file="/etc/aiia/config.toml",
            )
        )
    out.append(
        scenario(
            f"quiet after {QUIET} failures: empty network",
            many(PUBLISH, QUIET + 3),
            net=OFFLINE,
        )
    )
    long_failure = [
        step
        for _ in range(QUIET + 2)
        for step in ({"zeroconf": fails_to_start}, PUBLISH)
    ]
    out.append(scenario("a success after a long failure", [*long_failure, PUBLISH]))
    out.append(
        scenario(
            "failures speak again after a success",
            [
                *long_failure,
                PUBLISH,
                TEARDOWN,
                {"zeroconf": script(open_error="again")},
                PUBLISH,
            ],
        )
    )
    out.append(
        scenario(
            "a new network makes failures speak again",
            [*long_failure, move(OFFICE), {"zeroconf": fails_to_start}, PUBLISH],
        )
    )
    out.append(
        scenario(
            "the same network goes on quietly",
            [
                *long_failure,
                *[
                    step
                    for reason in ("retry", "network")
                    for step in ({"zeroconf": fails_to_start}, refresh(reason))
                ],
            ],
        )
    )
    out.append(
        scenario(
            "a wake makes failures speak again",
            [*long_failure, {"zeroconf": fails_to_start}, refresh("wake")],
        )
    )
    out.append(
        scenario(
            "a stop starts a clean count",
            [*long_failure, SHUT_DOWN, {"zeroconf": fails_to_start}, PUBLISH],
        )
    )
    out.append(
        scenario(
            "a bad setting is not a failure to count",
            [PUBLISH, PUBLISH],
            settings={"enabled": True, "service_name": "x" * 64},
        )
    )
    out.append(scenario("each retry counts once", many(PUBLISH, 4), net=OFFLINE))
    out.append(
        scenario(
            "failures on an empty network, then an address",
            [*many(PUBLISH, QUIET + 1), move(HOME), PUBLISH],
            net=OFFLINE,
        )
    )
    out.append(
        scenario(
            "a failure on one network and another on the next",
            [
                {"zeroconf": fails_to_start},
                PUBLISH,
                move(OFFICE),
                {"zeroconf": fails_to_start},
                PUBLISH,
                move(BOTH),
                PUBLISH,
            ],
        )
    )
    out.append(
        scenario(
            "a shut down during failure and publish again",
            [{"zeroconf": fails_to_start}, PUBLISH, SHUT_DOWN, PUBLISH, SHUT_DOWN],
        )
    )
    out.append(
        scenario(
            "a stop flag then a shut down",
            [PUBLISH, {"stop_flag": True}, SHUT_DOWN, PUBLISH],
        )
    )
    return out


SETTINGS_POOL = {
    "enabled": [True, True, True, False, "auto", "off", "on", 1, 0, "maybe", [], None],
    "hostname": [
        "ai.local",
        "my-mac.local",
        "AI.LOCAL",
        " pad ",
        "",
        None,
        5,
        "x" * 70,
        "a.b.c",
        ".local",
    ],
    "service_name": [
        "AI Intervention Agent",
        "Desk",
        "  padded  ",
        "",
        "x" * 64,
        "tab\tname",
        "\u00e9" * 32,
        5,
        None,
        "a._sub",
        "dots.in.name",
    ],
}


def random_settings(rng: random.Random) -> dict[str, Any]:
    settings: dict[str, Any] = {}
    for key, pool in SETTINGS_POOL.items():
        if rng.random() < 0.15:
            continue
        value = rng.choice(pool)
        # Null is the same as a missing key for the readers, and both are drawn.
        if value is not None or rng.random() < 0.5:
            settings[key] = value
    return settings


def random_script(rng: random.Random) -> dict[str, Any]:
    roll = rng.random()
    if roll < 0.55:
        return script()
    if roll < 0.67:
        return script(
            open_error=rng.choice(["Address already in use", "no multicast", "boom"])
        )
    if roll < 0.77:
        return script(
            register={"fail": rng.choice(["the socket is gone", "refused", "x"])}
        )
    if roll < 0.85:
        return script(
            register="name_taken", close_error=rng.choice([None, None, "closed twice"])
        )
    if roll < 0.93:
        return script(unregister_error=rng.choice(["no route", "gone"]))
    return script(close_error=rng.choice(["no route", "bad fd"]))


def random_step(rng: random.Random) -> dict[str, Any]:
    roll = rng.random() * 100
    if roll < 28:
        return PUBLISH
    if roll < 52:
        return refresh(rng.choice(["network", "network", "wake", "retry", "retry"]))
    if roll < 60:
        return TEARDOWN
    if roll < 74:
        return move(rng.choice(NETWORKS))
    if roll < 88:
        return {"zeroconf": random_script(rng)}
    if roll < 93:
        return {"settings": random_settings(rng)}
    if roll < 95:
        return {"stop_flag": rng.random() < 0.5}
    if roll < 97:
        return SHUT_DOWN
    if roll < 98:
        return {"listing_fails": rng.random() < 0.5}
    if roll < 99:
        return {"settings_error": rng.choice([None, "disk on fire"])}
    return {"config_file": rng.choice([None, "", "/tmp/x/config.toml"])}


def random_scenario(rng: random.Random, index: int) -> dict[str, Any]:
    host = rng.choice(
        ["0.0.0.0"] * 8
        + ["192.168.1.77", "127.0.0.1", "localhost", "::", "10.20.30.40"]
    )
    return scenario(
        f"random {index}",
        [random_step(rng) for _ in range(rng.randint(3, 22))],
        host=host,
        port=rng.choice([8081, 8081, 80, 18081, 65535]),
        settings=random_settings(rng),
        config_file=rng.choice([None, "/tmp/x/config.toml"]),
        net=rng.choice(NETWORKS),
        zeroconf_queue=[random_script(rng) for _ in range(rng.randint(0, 3))],
    )


rng = random.Random(1012)
specs = scenarios()
specs.extend(random_scenario(rng, index) for index in range(260))

data: dict[str, Any] = {
    "scenarios": [{"spec": spec, "timeline": Scenario(spec).run()} for spec in specs],
}
write_vectors("mdns_lifecycle", data)
