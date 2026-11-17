"""The host test wrapper leaves out what Chromium prints on a Linux machine with no D-Bus and no GPU.

A CI runner has no D-Bus session and no GPU. When the extension host tests start VS Code there,
Chromium logs every failed try as an ERROR line: about nine of them on GitHub's ``ubuntu-latest``
and up to twenty in a bare container, before the first test runs. ``run_vscode_host_tests.mjs``
drops exactly four messages, counts them, and says so. Every other Chromium line stays.

The samples come from the log of a real ``ubuntu-latest`` run and from runs in a Linux container.
The tests load the real script in Node: the filter on those samples, and the whole wrapper around
a stand-in command.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import textwrap
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WRAPPER = REPO_ROOT / "scripts" / "run_vscode_host_tests.mjs"

NODE_AVAILABLE = shutil.which("node") is not None

# The six lines, as Chromium prints them. GitHub's log trims the space at the end of the two
# object_proxy lines; a container keeps it.
BUS_NO_ADDRESS = (
    "[3331:1028/070727.942720:ERROR:dbus/bus.cc:408] Failed to connect to the bus: "
    'Could not parse server address: Unknown address type (examples of valid types are "tcp" '
    'and on UNIX "unix")'
)
BUS_NO_SOCKET = (
    "[142:1117/115001.581541:ERROR:dbus/bus.cc:408] Failed to connect to the bus: "
    "Failed to connect to socket /run/dbus/system_bus_socket: No such file or directory"
)
NAME_HAS_OWNER = (
    "[3331:1028/070727.954368:ERROR:dbus/object_proxy.cc:573] Failed to call method: "
    "org.freedesktop.DBus.NameHasOwner: object_path= /org/freedesktop/DBus: unknown error type:"
)
INHIBIT = (
    "[142:1117/115001.697479:ERROR:dbus/object_proxy.cc:573] Failed to call method: "
    "org.freedesktop.login1.Manager.Inhibit: object_path= /org/freedesktop/login1: "
    "unknown error type:"
)
GPU_EXIT = (
    "[3387:1028/070729.541325:ERROR:components/viz/service/main/viz_main_impl.cc:189] "
    "Exiting GPU process due to errors during initialization"
)
GPU_COMMAND_BUFFER = (
    "[270:1117/115001.769357:ERROR:gpu/ipc/client/command_buffer_proxy_impl.cc:128] "
    "ContextResult::kTransientFailure: Failed to send GpuControl.CreateCommandBuffer."
)
HEADLESS: list[str] = [
    BUS_NO_ADDRESS,
    BUS_NO_SOCKET,
    NAME_HAS_OWNER,
    INHIBIT,
    GPU_EXIT,
    GPU_COMMAND_BUFFER,
]

# The start of the test step of a real ubuntu-latest run (the log of GitHub Actions run
# 40647993678): nine Chromium lines, with two lines of VS Code itself between them.
UBUNTU_START: list[str] = [
    BUS_NO_ADDRESS,
    NAME_HAS_OWNER,
    BUS_NO_ADDRESS,
    BUS_NO_ADDRESS,
    BUS_NO_ADDRESS,
    BUS_NO_ADDRESS,
    NAME_HAS_OWNER,
    "\u001b[90m[main 2026-10-28T07:07:28.433Z]\u001b[0m update#setState disabled",
    "\u001b[90m[main 2026-10-28T07:07:28.434Z]\u001b[0m update#ctor - updates are disabled by "
    "the environment",
    BUS_NO_ADDRESS,
    GPU_EXIT,
    "workbench#open()",
]

NETWORK_LINE = "Failed to fetch"
# Another kind of noise, which the network filter takes (a Chromium line on purpose).
SSL_LINE = (
    "[76455:1020/191513.070284:ERROR:net/socket/ssl_client_socket_impl.cc:916] handshake failed; "
    "returned -1, SSL error code 1, net_error -100"
)
# A Chromium error that is not on the list, and so must show.
OTHER_CHROMIUM_ERROR = (
    "[142:1117/115001.581541:ERROR:gpu/ipc/host/gpu_process_host.cc:1] GPU process exited "
    "unexpectedly: exit_code=139"
)
LAUNCH_LINE = (
    "Warning: 'cached-data' is not in the list of known options, "
    "but still passed to Electron/Chromium."
)
SHUTDOWN_LINE = (
    "[main 2026-11-17T11:28:18.328Z] [UtilityProcess id: 1, type: fileWatcher, pid: 402]: "
    "crashed with code 15 and reason 'killed'"
)
STACK = (
    "    at cYe.queryRawGalleryExtensions (vscode-file://vscode-app/Users/me/repo/packages/"
    "vscode/.vscode-test/vscode-darwin-arm64-1.110.0/Visual%20Studio%20Code.app/Contents/"
    "Resources/app/out/vs/workbench/workbench.desktop.main.js:4850:49483)"
)

HEADLESS_NOTE = "VS Code printed about a Linux machine with no D-Bus and no GPU)"
NETWORK_NOTE = (
    "VS Code printed about its own marketplace, chat and alert lookups; "
    "the test instance has no reliable network)"
)
LAUNCH_NOTE = (
    "VS Code printed about --no-cached-data, a flag @vscode/test-electron passes to it)"
)
SHUTDOWN_NOTE = "VS Code printed about ending its file watcher when it quit)"


def _prefix_look_alikes(line: str) -> list[str]:
    """The same message behind a prefix, or inside a line, that Chromium does not write."""
    found = re.fullmatch(
        r"\[(\d+):(\d{4}/\d{6}\.\d{6}):([A-Z]+):([^\]]+)\] (.*)", line, re.DOTALL
    )
    assert found, line
    pid, when, severity, source, message = found.groups()
    return [
        f"[:{when}:{severity}:{source}] {message}",  # no process id
        f"[abc:{when}:{severity}:{source}] {message}",  # a process id that is not a number
        f"[{pid}:2026-10-28T07:07:29.541Z:{severity}:{source}] {message}",  # another time form
        f"[{pid}:{when[:11]}:{severity}:{source}] {message}",  # no microseconds
        f"[{pid}:{when[5:]}:{severity}:{source}] {message}",  # no date
        f"[{pid}:{when}:WARNING:{source}] {message}",  # not an ERROR line
        f"[{pid}:{when}:INFO:{source}] {message}",
        f"[{pid}:{when}:FATAL:{source}] {message}",
        f"[{pid}:{when}:error:{source}] {message}",
        f"[{pid}:{when}:{source}] {message}",  # no severity
        f"[{pid}:{when}:{severity}:{source}]{message}",  # no space after the bracket
        f"[{pid}:{when}:{severity}:{source.rsplit(':', 1)[0]}:] {message}",  # no source line
        f"[{pid}:{when}:{severity}:{source.rsplit(':', 1)[0]}] {message}",  # no source line number
        f"[{pid}:{when}:{severity}:{source}: {message}",  # no closing bracket
        f"{pid}:{when}:{severity}:{source}] {message}",  # no opening bracket
        message,  # no prefix at all
        " " + line,  # more text around the line
        "x" + line,
        line + "x",
        line + ".",
        line + " (again)",
        line + line,
        f"prefix {line}",
    ]


# Lines that look like the ones we leave out, and must stay.
KEPT: list[str] = [
    # another Chromium error: a real one must show
    OTHER_CHROMIUM_ERROR,
    "[142:1117/115001.581541:ERROR:ozone_platform_x11.cc:244] Missing X server or $DISPLAY",
    "[142:1117/115001.581541:FATAL:electron_main_delegate.cc:1] Could not start",
    # the same module, another message
    BUS_NO_SOCKET.replace("/run/dbus/system_bus_socket", "/run/user/1000/bus"),
    BUS_NO_SOCKET.replace(
        "Failed to connect to socket /run/dbus/system_bus_socket: No such file or directory",
        "Connection refused",
    ),
    BUS_NO_SOCKET.replace("No such file or directory", "Permission denied"),
    BUS_NO_ADDRESS.replace("Unknown address type", "Unknown transport"),
    NAME_HAS_OWNER.replace(
        "org.freedesktop.DBus.NameHasOwner", "org.freedesktop.DBus.ListNames"
    ),
    NAME_HAS_OWNER.replace(
        "org.freedesktop.DBus.NameHasOwner: object_path= /org/freedesktop/DBus",
        "org.freedesktop.Notifications.Notify: object_path= /org/freedesktop/Notifications",
    ),
    # the same message from another source file, or from another interface
    BUS_NO_SOCKET.replace("dbus/bus.cc", "dbus/bus.h"),
    NAME_HAS_OWNER.replace("dbus/object_proxy.cc", "dbus/object_manager.cc"),
    NAME_HAS_OWNER.replace(
        "org.freedesktop.DBus.NameHasOwner", "org.example.DBus.NameHasOwner"
    ),
    GPU_COMMAND_BUFFER.replace(
        "command_buffer_proxy_impl.cc", "command_buffer_proxy_impl.h"
    ),
    # a method that belongs to the other object path
    NAME_HAS_OWNER.replace("/org/freedesktop/DBus:", "/org/freedesktop/login1:"),
    INHIBIT.replace("/org/freedesktop/login1:", "/org/freedesktop/DBus:"),
    INHIBIT.replace("Inhibit", "PowerOff"),
    # an error type after the colon is a real answer of a bus
    NAME_HAS_OWNER + " org.freedesktop.DBus.Error.ServiceUnknown",
    # one space at the end of an object_proxy line is what Chromium prints; two are not
    NAME_HAS_OWNER + "  ",
    INHIBIT + "  ",
    # the other lines end at the last character
    BUS_NO_ADDRESS + " ",
    BUS_NO_SOCKET + " ",
    GPU_EXIT + " ",
    GPU_COMMAND_BUFFER + " ",
    GPU_EXIT + ": code 1",
    GPU_EXIT.replace("Exiting GPU process", "GPU process exited"),
    GPU_EXIT.replace("viz_main_impl.cc", "viz_main_impl.h"),
    GPU_EXIT.replace("components/viz", "components/Viz"),
    GPU_COMMAND_BUFFER.replace("kTransientFailure", "kFatalFailure"),
    GPU_COMMAND_BUFFER.replace("kTransientFailure", "kSuccess"),
    GPU_COMMAND_BUFFER.replace("CreateCommandBuffer", "DestroyCommandBuffer"),
    GPU_COMMAND_BUFFER.replace("GpuControl", "GpuChannel"),
    # nothing to do with it
    "",
    "  197 passing (1m)",
    "  1 failing",
    "Failed to connect to the bus",
    "[ERROR] [ext] event=sse.connect_failed reason=boom",
    # every real line, behind a prefix, or inside a line, that Chromium does not write
    *[look_alike for line in HEADLESS for look_alike in _prefix_look_alikes(line)],
]


def _run_node(source: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["node", "--input-type=module", "-e", source],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )


@unittest.skipUnless(NODE_AVAILABLE, "node runtime unavailable")
class TestHeadlessLineFilter(unittest.TestCase):
    def _classify(self, lines: list[str]) -> list[bool]:
        script = textwrap.dedent(
            f"""
            import {{ isHeadlessNoise }} from {json.dumps(WRAPPER.as_uri())};
            const lines = {json.dumps(lines)};
            console.log(JSON.stringify(lines.map((line) => isHeadlessNoise(line))));
            """
        )
        result = _run_node(script)
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_the_six_lines_of_a_real_run_are_left_out(self) -> None:
        self.assertEqual(self._classify(HEADLESS), [True] * len(HEADLESS))

    def test_the_space_at_the_end_of_an_object_proxy_line_may_be_there_or_not(
        self,
    ) -> None:
        lines = [NAME_HAS_OWNER, NAME_HAS_OWNER + " ", INHIBIT, INHIBIT + " "]
        self.assertEqual(self._classify(lines), [True, True, True, True])

    def test_the_process_the_time_and_the_source_line_may_differ(self) -> None:
        lines: list[str] = [
            GPU_EXIT.replace("[3387:1028/070729.541325:", "[1:0101/000000.000000:"),
            GPU_EXIT.replace(
                "[3387:1028/070729.541325:", "[99999999:1231/235959.999999:"
            ),
            GPU_EXIT.replace("viz_main_impl.cc:189]", "viz_main_impl.cc:7]"),
            GPU_EXIT.replace("viz_main_impl.cc:189]", "viz_main_impl.cc:123456]"),
            BUS_NO_SOCKET.replace("bus.cc:408", "bus.cc:399"),
            NAME_HAS_OWNER.replace("object_proxy.cc:573", "object_proxy.cc:2"),
            GPU_COMMAND_BUFFER.replace("impl.cc:128", "impl.cc:129"),
        ]
        self.assertEqual(self._classify(lines), [True] * len(lines))

    def test_colour_codes_do_not_hide_a_line_from_the_filter(self) -> None:
        lines = [f"\u001b[91m{line}\u001b[0m" for line in HEADLESS]
        self.assertEqual(self._classify(lines), [True] * len(lines))

    def test_every_line_is_judged_on_its_own(self) -> None:
        lines = [GPU_EXIT, "workbench#open()", INHIBIT, "  1 passing", GPU_EXIT]
        self.assertEqual(self._classify(lines), [True, False, True, False, True])

    def test_a_line_that_merely_looks_similar_stays(self) -> None:
        taken = [
            line for line, hit in zip(KEPT, self._classify(KEPT), strict=True) if hit
        ]
        self.assertEqual(taken, [], "these lines must stay in the output")

    def test_the_look_alikes_are_all_different_and_none_is_a_real_line(self) -> None:
        self.assertEqual(
            len(set(KEPT)), len(KEPT), "a repeated sample tests nothing new"
        )
        self.assertEqual(set(KEPT) & set(HEADLESS), set())

    def test_the_other_kinds_of_noise_are_not_claimed(self) -> None:
        lines = [NETWORK_LINE, SSL_LINE, LAUNCH_LINE, SHUTDOWN_LINE]
        self.assertEqual(self._classify(lines), [False, False, False, False])

    def test_the_source_has_four_patterns_and_each_is_anchored_at_both_ends(
        self,
    ) -> None:
        source = WRAPPER.read_text(encoding="utf-8")
        block = source.split("const HEADLESS_LINES = [", 1)[1].split("\n];", 1)[0]
        patterns = [line.strip() for line in block.splitlines() if line.strip()]
        self.assertEqual(
            len(patterns), 4, "the four messages, not a family of messages"
        )
        for pattern in patterns:
            self.assertTrue(
                pattern.startswith("/^\\["),
                "a pattern that can match in the middle of a line could hide another line",
            )
            self.assertTrue(
                pattern.endswith("$/,"),
                "a pattern that can stop before the end of a line could hide more than it names",
            )
            self.assertIn(":ERROR:", pattern, "only ERROR lines of Chromium")


@unittest.skipUnless(NODE_AVAILABLE, "node runtime unavailable")
class TestWrapperAroundACommand(unittest.TestCase):
    def _run(self, child_source: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["node", str(WRAPPER), "--", "node", "-e", child_source],
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )

    def test_the_start_of_a_real_ubuntu_run_loses_nine_lines_and_keeps_the_rest(
        self,
    ) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                for (const line of {json.dumps(UBUNTU_START)}) console.error(line);
                console.log("  2 passing (1s)");
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        kept = [line for line in UBUNTU_START if line not in HEADLESS]
        self.assertEqual(len(kept), 3)
        self.assertEqual(result.stderr, "".join(line + "\n" for line in kept))
        self.assertEqual(
            result.stdout, "  2 passing (1s)\n(left out 9 lines " + HEADLESS_NOTE + "\n"
        )

    def test_the_note_says_one_line_for_one_line(self) -> None:
        result = self._run(
            f'console.log("  1 passing"); console.error({json.dumps(GPU_EXIT)});'
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout, "  1 passing\n(left out 1 line " + HEADLESS_NOTE + "\n"
        )
        self.assertEqual(result.stderr, "")

    def test_a_line_on_either_output_stream_is_left_out(self) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.log({json.dumps(BUS_NO_SOCKET)});
                console.error({json.dumps(INHIBIT + " ")});
                console.log("  1 passing");
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        self.assertEqual(
            result.stdout, "  1 passing\n(left out 2 lines " + HEADLESS_NOTE + "\n"
        )

    def test_the_four_kinds_are_counted_apart_and_each_has_its_own_note(self) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.error({json.dumps(GPU_EXIT)});
                console.log({json.dumps(SHUTDOWN_LINE)});
                console.error({json.dumps(LAUNCH_LINE)});
                console.log({json.dumps(NETWORK_LINE)});
                console.log("  2 passing (1s)");
                console.error({json.dumps(BUS_NO_ADDRESS)});
                console.error({json.dumps(NETWORK_LINE)});
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout,
            "  2 passing (1s)\n"
            "(left out 2 lines " + NETWORK_NOTE + "\n"
            "(left out 1 line " + LAUNCH_NOTE + "\n"
            "(left out 1 line " + SHUTDOWN_NOTE + "\n"
            "(left out 2 lines " + HEADLESS_NOTE + "\n",
        )

    def test_a_run_without_such_lines_prints_no_note_about_them(self) -> None:
        result = self._run(
            'console.log("  1 passing"); console.log("workbench#open()");'
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "  1 passing\nworkbench#open()\n")
        self.assertEqual(result.stderr, "")

    def test_the_output_of_a_run_with_these_lines_has_nothing_that_reads_as_a_failure(
        self,
    ) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                for (const line of {json.dumps(HEADLESS)}) console.error(line);
                console.log("  1 passing");
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotRegex(
            result.stdout + result.stderr,
            re.compile(r"\berror\b|\bwarning\b|\bcrash|\bfail", re.I),
        )

    def test_a_chromium_error_that_is_not_on_the_list_still_shows(self) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.error({json.dumps(GPU_EXIT)});
                console.error({json.dumps(OTHER_CHROMIUM_ERROR)});
                console.log("  1 passing");
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, OTHER_CHROMIUM_ERROR + "\n")
        self.assertEqual(
            result.stdout, "  1 passing\n(left out 1 line " + HEADLESS_NOTE + "\n"
        )

    def test_a_failing_run_keeps_its_exit_code_and_its_failure_output(self) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.log("  1 failing");
                console.error("AssertionError [ERR_ASSERTION]: expected 3 to be above 5");
                console.error({json.dumps(GPU_EXIT)});
                process.exit(3);
                """
            )
        )
        self.assertEqual(result.returncode, 3)
        self.assertIn("1 failing", result.stdout)
        self.assertIn("AssertionError [ERR_ASSERTION]", result.stderr)
        self.assertIn("(left out 1 line " + HEADLESS_NOTE, result.stdout)
        self.assertNotIn("viz_main_impl", result.stdout + result.stderr)

    def test_the_lines_of_a_look_alike_stay_and_are_not_counted(self) -> None:
        result = self._run(f"for (const line of {json.dumps(KEPT)}) console.log(line);")
        self.assertEqual(result.returncode, 0, result.stderr)
        # every look-alike comes through unchanged and in order, with no note after it
        self.assertEqual(result.stdout, "".join(line + "\n" for line in KEPT))
        self.assertEqual(result.stderr, "")

    def test_a_line_of_this_kind_ends_a_stack_pass_and_does_not_start_one(self) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.log({json.dumps(NETWORK_LINE)});
                console.log({json.dumps(STACK)});
                console.log({json.dumps(GPU_EXIT)});
                console.log({json.dumps(STACK)});
                console.log("  1 passing");
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        # the network line and its own stack are two left-out lines; the second stack stays
        self.assertEqual(
            result.stdout,
            STACK + "\n  1 passing\n"
            "(left out 2 lines " + NETWORK_NOTE + "\n"
            "(left out 1 line " + HEADLESS_NOTE + "\n",
        )


if __name__ == "__main__":
    unittest.main()
