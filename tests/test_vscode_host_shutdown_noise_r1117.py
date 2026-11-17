"""The host test wrapper leaves out the line VS Code prints about its file watcher when it quits.

When the extension host tests end, VS Code stops its file watcher with SIGTERM and logs that as a
crash, in red, after the last test. A run in a Linux container printed it with exit code 0 and
all tests passing, and another run of the same code did not. ``run_vscode_host_tests.mjs`` drops
exactly that line, counts it, and says so. Every other "crashed" line, and every other line,
stays.

The tests load the real script in Node: the filter on samples taken from a real run, and the
whole wrapper around a stand-in command.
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

# Printed by VS Code 1.110.0 on Linux (arm64, xvfb) after the last test of the extension.
SHUTDOWN_LINE = (
    "[main 2026-11-17T11:28:18.328Z] [UtilityProcess id: 1, type: fileWatcher, pid: 402]: "
    "crashed with code 15 and reason 'killed'"
)
# The way the terminal received it: only the start of the line is coloured.
COLOURED_LINE = SHUTDOWN_LINE.replace(
    "[main 2026-11-17T11:28:18.328Z]",
    "\u001b[91m[main 2026-11-17T11:28:18.328Z]\u001b[0m",
    1,
)
# The line that VS Code prints just before it, in the same run. It stays.
EXTENSION_HOST_LINE = (
    "[main 2026-11-17T11:28:18.318Z] Extension host with pid 430 exited with code: 0, "
    "signal: unknown."
)

LAUNCH_LINE = (
    "Warning: 'cached-data' is not in the list of known options, "
    "but still passed to Electron/Chromium."
)
NETWORK_LINE = "Failed to fetch"
STACK = (
    "    at cYe.queryRawGalleryExtensions (vscode-file://vscode-app/Users/me/repo/packages/"
    "vscode/.vscode-test/vscode-darwin-arm64-1.110.0/Visual%20Studio%20Code.app/Contents/"
    "Resources/app/out/vs/workbench/workbench.desktop.main.js:4850:49483)"
)

SHUTDOWN_NOTE = "VS Code printed about ending its file watcher when it quit)"
LAUNCH_NOTE = (
    "VS Code printed about --no-cached-data, a flag @vscode/test-electron passes to it)"
)
NETWORK_NOTE = (
    "VS Code printed about its own marketplace, chat and alert lookups; "
    "the test instance has no reliable network)"
)

# Lines that look like the one we leave out, and must stay.
KEPT = [
    EXTENSION_HOST_LINE,
    # another process that was killed
    SHUTDOWN_LINE.replace("fileWatcher", "ptyHost"),
    SHUTDOWN_LINE.replace("fileWatcher", "sharedProcess"),
    SHUTDOWN_LINE.replace("fileWatcher", "extensionHost"),
    SHUTDOWN_LINE.replace("fileWatcher", "fileWatcherX"),
    SHUTDOWN_LINE.replace("fileWatcher", "FileWatcher"),
    # the same process, another way to end
    SHUTDOWN_LINE.replace("code 15", "code 1"),
    SHUTDOWN_LINE.replace("code 15", "code 139"),
    SHUTDOWN_LINE.replace("code 15", "code 152"),
    SHUTDOWN_LINE.replace("code 15", "code -15"),
    SHUTDOWN_LINE.replace("'killed'", "'crashed'"),
    SHUTDOWN_LINE.replace("'killed'", "'oom'"),
    SHUTDOWN_LINE.replace("'killed'", "'launch-failed'"),
    SHUTDOWN_LINE.replace("'killed'", '"killed"'),
    SHUTDOWN_LINE.replace("'killed'", "killed"),
    SHUTDOWN_LINE.replace("crashed", "exited"),
    SHUTDOWN_LINE.replace("crashed", "Crashed"),
    # the same sentence, but not the whole line
    " " + SHUTDOWN_LINE,
    "x" + SHUTDOWN_LINE,
    SHUTDOWN_LINE + " ",
    SHUTDOWN_LINE + ".",
    SHUTDOWN_LINE + " Restarting.",
    SHUTDOWN_LINE + SHUTDOWN_LINE,
    SHUTDOWN_LINE.split("]: ", 1)[1],
    # a prefix that is not the one VS Code writes
    SHUTDOWN_LINE.replace(
        "[main 2026-11-17T11:28:18.328Z]", "[renderer 2026-11-17T11:28:18.328Z]"
    ),
    SHUTDOWN_LINE.replace("[main 2026-11-17T11:28:18.328Z] ", "[main] "),
    SHUTDOWN_LINE.replace("2026-11-17T11:28:18.328Z", "2026-11-17 11:28:18.328"),
    SHUTDOWN_LINE.replace("2026-11-17T11:28:18.328Z", "2026-11-17T11:28:18Z"),
    SHUTDOWN_LINE.replace("] [UtilityProcess", "][UtilityProcess"),
    SHUTDOWN_LINE.replace("[main ", "[Main "),
    # the numbers are numbers
    SHUTDOWN_LINE.replace("id: 1,", "id: x,"),
    SHUTDOWN_LINE.replace("pid: 402", "pid: abc"),
    SHUTDOWN_LINE.replace("pid: 402]", "pid: ]"),
    # nothing to do with it
    "",
    "  197 passing (1m)",
    "  1 failing",
    "[ERROR] [ext] event=sse.connect_failed reason=boom",
    "UtilityProcess",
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
class TestShutdownLineFilter(unittest.TestCase):
    def _classify(self, lines: list[str]) -> list[bool]:
        script = textwrap.dedent(
            f"""
            import {{ isShutdownNoise }} from {json.dumps(WRAPPER.as_uri())};
            const lines = {json.dumps(lines)};
            console.log(JSON.stringify(lines.map((line) => isShutdownNoise(line))));
            """
        )
        result = _run_node(script)
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_the_line_vscode_prints_when_it_quits_is_left_out(self) -> None:
        self.assertEqual(self._classify([SHUTDOWN_LINE]), [True])

    def test_colour_codes_do_not_hide_the_line_from_the_filter(self) -> None:
        self.assertIn("\u001b[91m", COLOURED_LINE)
        self.assertEqual(self._classify([COLOURED_LINE]), [True])

    def test_a_line_that_merely_looks_similar_stays(self) -> None:
        for line in KEPT:
            with self.subTest(line=line[:90]):
                self.assertEqual(self._classify([line]), [False])

    def test_every_line_is_judged_on_its_own(self) -> None:
        lines = [SHUTDOWN_LINE, EXTENSION_HOST_LINE, SHUTDOWN_LINE, SHUTDOWN_LINE]
        self.assertEqual(self._classify(lines), [True, False, True, True])

    def test_the_source_has_one_pattern_and_it_is_anchored_at_both_ends(self) -> None:
        source = WRAPPER.read_text(encoding="utf-8")
        block = source.split("const SHUTDOWN_LINES = [", 1)[1].split("];", 1)[0]
        patterns = [line.strip() for line in block.splitlines() if line.strip()]
        self.assertEqual(len(patterns), 1, "one exact line, not a family of lines")
        pattern = patterns[0]
        self.assertTrue(
            pattern.startswith("/^"),
            "a pattern that can match in the middle of a line could hide ours",
        )
        self.assertTrue(
            pattern.endswith("$/,"),
            "a pattern that can stop before the end of a line could hide ours",
        )
        for part in ("fileWatcher", "code 15", "reason 'killed'"):
            self.assertIn(part, pattern, "the pattern names what it hides")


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

    def test_the_line_is_left_out_and_the_note_says_what_it_was(self) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.log("  2 passing (1s)");
                console.log({json.dumps(EXTENSION_HOST_LINE)});
                console.log({json.dumps(COLOURED_LINE)});
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout,
            "  2 passing (1s)\n"
            + EXTENSION_HOST_LINE
            + "\n(left out 1 line "
            + SHUTDOWN_NOTE
            + "\n",
        )
        self.assertEqual(result.stderr, "")

    def test_the_line_is_left_out_on_the_error_stream_too(self) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.log("  2 passing (1s)");
                console.error({json.dumps(SHUTDOWN_LINE)});
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        self.assertEqual(
            result.stdout, "  2 passing (1s)\n(left out 1 line " + SHUTDOWN_NOTE + "\n"
        )

    def test_the_count_is_in_the_plural_for_more_than_one_line(self) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.log({json.dumps(SHUTDOWN_LINE)});
                console.error({json.dumps(COLOURED_LINE)});
                console.log({json.dumps(SHUTDOWN_LINE)});
                console.log("  2 passing (1s)");
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout, "  2 passing (1s)\n(left out 3 lines " + SHUTDOWN_NOTE + "\n"
        )

    def test_the_three_kinds_are_counted_apart_and_each_has_its_own_note(self) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.log({json.dumps(SHUTDOWN_LINE)});
                console.log({json.dumps(NETWORK_LINE)});
                console.error({json.dumps(LAUNCH_LINE)});
                console.log("  2 passing (1s)");
                console.error({json.dumps(NETWORK_LINE)});
                console.log({json.dumps(SHUTDOWN_LINE)});
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout,
            "  2 passing (1s)\n"
            "(left out 2 lines " + NETWORK_NOTE + "\n"
            "(left out 1 line " + LAUNCH_NOTE + "\n"
            "(left out 2 lines " + SHUTDOWN_NOTE + "\n",
        )

    def test_a_run_without_the_line_prints_no_note_about_it(self) -> None:
        result = self._run(
            f'console.log("  1 passing"); console.log({json.dumps(EXTENSION_HOST_LINE)});'
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "  1 passing\n" + EXTENSION_HOST_LINE + "\n")
        self.assertEqual(result.stderr, "")

    def test_the_output_of_a_run_with_the_line_has_nothing_that_reads_as_a_failure(
        self,
    ) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.log("  1 passing");
                console.log({json.dumps(COLOURED_LINE)});
                """
            )
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotRegex(
            result.stdout + result.stderr,
            re.compile(r"\berror\b|\bwarning\b|\bcrash", re.I),
        )

    def test_a_failing_run_keeps_its_exit_code_and_its_failure_output(self) -> None:
        result = self._run(
            textwrap.dedent(
                f"""
                console.log("  1 failing");
                console.error("AssertionError [ERR_ASSERTION]: expected 3 to be above 5");
                console.error({json.dumps(SHUTDOWN_LINE)});
                process.exit(3);
                """
            )
        )
        self.assertEqual(result.returncode, 3)
        self.assertIn("1 failing", result.stdout)
        self.assertIn("AssertionError [ERR_ASSERTION]", result.stderr)
        self.assertIn("(left out 1 line " + SHUTDOWN_NOTE, result.stdout)
        self.assertNotIn("fileWatcher", result.stdout + result.stderr)

    def test_the_lines_of_a_look_alike_stay_and_are_not_counted(self) -> None:
        result = self._run(f"for (const line of {json.dumps(KEPT)}) console.log(line);")
        self.assertEqual(result.returncode, 0, result.stderr)
        # every look-alike comes through unchanged and in order, with no note after it
        self.assertEqual(result.stdout, "".join(line + "\n" for line in KEPT))
        self.assertEqual(result.stderr, "")

    def test_the_line_ends_a_stack_pass_and_does_not_start_one(self) -> None:
        # The lines of a stack after a network line are left out with it. The shutdown line ends
        # that pass, and a stack after the shutdown line is an ordinary line.
        result = self._run(
            textwrap.dedent(
                f"""
                console.log({json.dumps(NETWORK_LINE)});
                console.log({json.dumps(STACK)});
                console.log({json.dumps(SHUTDOWN_LINE)});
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
            "(left out 1 line " + SHUTDOWN_NOTE + "\n",
        )


if __name__ == "__main__":
    unittest.main()
