"""R1088: a reference into the code points at something that exists, and a rationale comment gives the reason that is true.

Reading the comments and pages that explain *why* the code is the way it is, against the code, found
statements that had been true once (or never) and tests that locked them in:

* the ``RLock`` rationales of ``web_ui.py`` (R331) and ``config_manager.py`` (R336) named their
  reentry chains by line number (``web_ui_config_sync.py:128`` -> ``:137`` -> ``:47``; ``set()`` at line
  1131 -> 1167 -> 997 -> 948).  None of those lines held that code any more, and the R331 chain
  (registration -> ``_sync_existing_tasks_timeout_from_config`` -> the same lock) had been removed by
  R702.  The lock is still reentrant, by another route: the registration function's own nested
  ``with``.  The R336 header named ``set_value`` and ``set_section``, which do not exist (``set``,
  ``update`` and ``update_section`` do);
* ``_classify_last_error``'s docstring and the R145 tests named ``_send_to_provider``, which does not
  exist (``_send_single_notification`` writes ``last_error``), and gave a Bark ``str(dict)`` as what a
  Bark failure leaves (it is written only for debug and test events);
* ``docs/perf-lock-watchdog-r321.md`` and the ``_LOCK_WATCHDOG_SCAN_INTERVAL_S`` docstring said a
  deadlock reaches the log after 5 s at the earliest (the watchdog waits 30 s, so 30-35 s);
* ``docs/perf-fetch-retry-backoff-r314.md`` said ``_close_orphan_task_best_effort`` retries (the loop
  is in ``_settle_unanswered_task`` and re-fetches the answer), compared the retry budget with a 240 s
  default (it is 600 s), quoted telemetry that never existed and pointed at a test glob that matched
  nothing; its test locked the wrong consumer;
* ``docs/noise-levels*.md`` cited ``webview-ui.js L1509`` and fenced code as ``1517:1534:path``, named
  ``updateIndicators`` (it is ``applyStatusBarPresentation`` now) and quoted the old body;
  ``.pre-commit-config.yaml`` said the minified assets are not tracked (they have been since v1.8.1)
  and cited a line of ``ci_gate.py``; ``pyproject.toml`` named a script for unused dependencies that
  is not there; ``docs/perf-web-asset-pipeline*.md`` named a test file it would have to write.

What this module pins (facts, not wording):

* no living page and no code comment cites a source line (``file.py:123``, ``file.py L123``,
  ``file.py line 123``, a ``12:34:path`` fence): the next edit moves the line and the reference
  starts to lie, while a function name stays findable.  ``tests/`` is out of scope on purpose: the
  docstrings there say where a bug was when the test was written;
* every repo path a living page puts in backticks (globs included) is a file git knows, when its
  first directory is one of the repo's;
* the lock rationales as runtime facts, by recording how deep a thread holds the lock when each
  function takes it: the registration function holds the callback lock twice at once, the callback
  once; ``ConfigManager.set`` / ``update`` / ``update_section`` reach ``_schedule_save`` with the
  lock already held; the ``network_security`` setters write at once and never reach it;
* what ``_classify_last_error`` documents as its input is what ``_send_single_notification`` (and the
  Bark provider behind it) really leaves in ``last_error``.

The scanners are tested on small samples, so that a pin that matches nothing cannot pass unseen.

Pattern: A (documentation vs. repository facts) + runtime behaviour.
"""

from __future__ import annotations

import fnmatch
import os
import re
import subprocess
import sys
import threading
from collections.abc import Callable, Iterator
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest

from ai_intervention_agent.notification_manager import (
    NotificationManager,
    NotificationType,
)
from tests.test_documented_commands_and_endpoints_exist_r872 import (
    CODE_SUFFIXES,
    code_files,
    code_text,
    living_docs,
    read,
    rel,
)
from tests.test_notification_manager import _make_event, _make_manager

REPO = Path(__file__).resolve().parents[1]

# --------------------------------------------------------------------------- the files git knows

#: Directories, by name, that hold what is built or installed, for the walk that stands in for git.
WALK_SKIPPED_DIRS = frozenset({"node_modules", "dist", "out", "__pycache__"})


def walked_files(root: Path = REPO) -> list[str]:
    """Every file under ``root``, as a posix path, skipping build output and hidden directories
    (but not ``.github``)."""
    found: list[str] = []
    for current, directories, names in os.walk(root):
        directories[:] = sorted(
            d
            for d in directories
            if d not in WALK_SKIPPED_DIRS and (not d.startswith(".") or d == ".github")
        )
        found.extend(
            Path(current, name).relative_to(root).as_posix() for name in sorted(names)
        )
    return found


def repo_files(root: Path = REPO) -> list[str]:
    """The files git tracks or would add (not the ignored ones), as posix paths; a walk without git."""
    try:
        done = subprocess.run(
            [
                "git",
                "-C",
                str(root),
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ],
            capture_output=True,
            check=True,
            timeout=60,
        )
    except (OSError, subprocess.SubprocessError):
        return walked_files(root)
    names = [name for name in done.stdout.decode("utf-8").split("\0") if name]
    return sorted(name for name in names if (root / name).is_file()) or walked_files(
        root
    )


def directory_names(files: list[str]) -> frozenset[str]:
    """Every directory name that occurs in the paths of ``files``."""
    return frozenset(part for name in files for part in name.split("/")[:-1])


# --------------------------------------------------------------------------- (A) source-line references

FILE_EXT = r"(?:py|pyi|js|mjs|cjs|ts|css|html|toml|ya?ml|json|md|sh|ini)"
#: ASCII word characters only: a name may be glued to Chinese text (``见server_feedback.py:206行``).
_W = "A-Za-z0-9_"
_NAME = rf"(?P<name>[{_W}.\-]+\.{FILE_EXT})"
_DIRS = rf"(?<![{_W}/.\-])(?:[{_W}.\-]+/)*"

#: ``server_feedback.py:206``, ``i18n.py:103-105``
COLON_REF = re.compile(rf"{_DIRS}{_NAME}:(?P<line>\d+)(?:[-\u2013]\d+)?(?![{_W}])")
#: ``main.css L7475``, ``extension.ts L166/L252``
L_REF = re.compile(rf"{_DIRS}{_NAME} +L(?P<line>\d+)(?![{_W}])")
#: ``app.js line 538``, ``app.js 第 538 行``, ``app.js 行 538``
WORD_REF = re.compile(rf"{_DIRS}{_NAME}[ ,]*(?:\u7b2c *|lines? |\u884c *)(?P<line>\d+)")
#: a fenced block opened as a code reference: three backticks, ``12:34:path``
FENCE_REF = re.compile(r"^ *```\d+:\d+:\S+", re.M)

LineRef = tuple[int, str]


def line_of(text: str, offset: int) -> int:
    return text.count("\n", 0, offset) + 1


def line_references(text: str, names: frozenset[str]) -> list[LineRef]:
    """Each citation of a source line in ``text``, as ``(line, the text as written)``: a file of the
    repo (its name is in ``names``) followed by a line number, or a fence opened as ``12:34:path``."""
    found: set[LineRef] = set()
    for pattern in (COLON_REF, L_REF, WORD_REF):
        for match in pattern.finditer(text):
            if match.group("name") in names:
                found.add((line_of(text, match.start()), match.group(0)))
    for match in FENCE_REF.finditer(text):
        found.add((line_of(text, match.start()), match.group(0).strip()))
    return sorted(found)


#: Libraries copied in from elsewhere (not all minified, so not told apart by name alone): their
#: comments are not ours to edit.
VENDORED = re.compile(
    r"(?:^|/)(?:(?:marked|prism|lottie)\.[^/]+|tex-mml-[a-z]+\.[^/]+)$"
    r"|/(?:mathjax|lottie|input/tex)/"
)

#: The comments live in these as well as in the code roots of R872.
COMMENTED_SUFFIXES = frozenset(CODE_SUFFIXES | {".css", ".json"})
COMMENTED_TOP_LEVEL = (".pre-commit-config.yaml", "Makefile")


def is_ours(name: str) -> bool:
    return ".min." not in name and VENDORED.search(name) is None


def commented_files() -> list[Path]:
    """The code, configuration and build files whose comments are read: the code roots of R872 (with
    CSS and JSON) and the two top-level files that hold comments, minus minified and vendored files."""
    paths = [*code_files(COMMENTED_SUFFIXES)]
    paths.extend(REPO / name for name in COMMENTED_TOP_LEVEL if (REPO / name).is_file())
    return [path for path in paths if is_ours(rel(path))]


# --------------------------------------------------------------------------- (D) repo paths in docs

#: A directory name in a path a doc gives; ``.github`` is the one hidden directory a doc names.
_SEGMENT = rf"(?:\.github|[{_W}*\-][{_W}.*\-]*)"
PATH_REF = re.compile(
    rf"(?<![{_W}/.\-~$])((?:\.\./|\./)*(?:{_SEGMENT}/)+[{_W}*\-][{_W}.*\-]*\.{FILE_EXT})(?![{_W}/])"
)
SPAN = re.compile(r"`([^`\n]+)`")


def unfenced(text: str) -> str:
    """``text`` with the lines of fenced blocks (and the fences) emptied, so line numbers still match.
    What a block holds is commands and sample output, which other tests read."""
    kept: list[str] = []
    fenced = False
    for line in text.split("\n"):
        if line.lstrip().startswith(("```", "~~~")):
            fenced = not fenced
            kept.append("")
        else:
            kept.append("" if fenced else line)
    return "\n".join(kept)


def path_mentions(text: str) -> list[tuple[int, str]]:
    """The repo-looking paths a page puts in backticks outside fenced blocks, with their lines."""
    found: list[tuple[int, str]] = []
    for number, line in enumerate(unfenced(text).split("\n"), start=1):
        for span in SPAN.finditer(line):
            found.extend((number, m.group(1)) for m in PATH_REF.finditer(span.group(1)))
    return found


def resolves(
    mention: str, doc: Path, files: list[str], directories: frozenset[str]
) -> bool | None:
    """Whether a path mentioned in ``doc`` is a file git knows: as written from the repo root, as
    the tail of a path, or (``../`` first) relative to the page.  ``None`` when the path is not about
    the repo: its first directory is not one of the repo's (``dist/``, ``node_modules/``)."""
    written = mention.removeprefix("./")
    if written.startswith("../"):
        try:
            from_root = Path(os.path.normpath(doc.parent / written)).relative_to(REPO)
        except ValueError:
            return False
        written = from_root.as_posix()
    if written.split("/")[0] not in directories:
        return None
    return any(
        fnmatch.fnmatchcase(name, written) or fnmatch.fnmatchcase(name, f"*/{written}")
        for name in files
    )


# --------------------------------------------------------------------------- (B) the lock rationales


class DepthRecordingRLock:
    """A real ``RLock`` that records, for each acquisition, the function that took it and how many
    times the lock was held right after (1 = a plain acquisition, 2 or more = a reentry)."""

    def __init__(self) -> None:
        self._lock = threading.RLock()
        self._depth = 0  # only the holder touches it
        self.acquisitions: list[tuple[str, int]] = []

    def _take(self, taker: str, blocking: bool, timeout: float) -> bool:
        taken = self._lock.acquire(blocking, timeout)
        if taken:
            self._depth += 1
            self.acquisitions.append((taker, self._depth))
        return taken

    def acquire(self, blocking: bool = True, timeout: float = -1) -> bool:
        return self._take(sys._getframe(1).f_code.co_name, blocking, timeout)

    def release(self) -> None:
        self._depth -= 1
        self._lock.release()

    def __enter__(self) -> bool:
        return self._take(sys._getframe(1).f_code.co_name, True, -1)

    def __exit__(self, *exc: object) -> None:
        self.release()


class FakeConfig:
    """What ``web_ui`` reads from ``get_config()`` here: one section, and a place to register a callback."""

    def __init__(self, frontend_countdown: int) -> None:
        self.frontend_countdown = frontend_countdown
        self.callbacks: list[Callable[[], None]] = []

    def get_section(self, name: str) -> dict[str, int]:
        assert name == "feedback"
        return {"frontend_countdown": self.frontend_countdown}

    def register_config_change_callback(self, callback: Callable[[], None]) -> None:
        self.callbacks.append(callback)


class FakeQueue:
    def __init__(self) -> None:
        self.updated: list[int] = []

    def update_auto_resubmit_timeout_for_all(self, seconds: int) -> int:
        self.updated.append(seconds)
        return 0


REGISTER = "_ensure_feedback_timeout_hot_reload_callback_registered"
CALLBACK = "_sync_existing_tasks_timeout_from_config"


@pytest.fixture
def web_ui_module(monkeypatch: pytest.MonkeyPatch) -> Any:
    """``web_ui`` with a recording lock in place of the callback lock and the registration state
    reset; ``monkeypatch`` undoes every change after the test."""
    import ai_intervention_agent.web_ui as web_ui

    monkeypatch.setattr(
        web_ui, "_FEEDBACK_TIMEOUT_CALLBACK_LOCK", DepthRecordingRLock()
    )
    monkeypatch.setattr(web_ui, "_FEEDBACK_TIMEOUT_CALLBACK_REGISTERED", False)
    monkeypatch.setattr(web_ui, "_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT", None)
    monkeypatch.setattr(web_ui, "_CURRENT_WEB_UI_INSTANCE", None)
    return web_ui


@pytest.fixture
def config_manager(tmp_path: Path) -> Iterator[tuple[Any, DepthRecordingRLock]]:
    """A ``ConfigManager`` on a file of its own whose lock records, and its recorder.  A save the test
    schedules is cancelled afterwards, so nothing is written later."""
    from ai_intervention_agent.config_manager import ConfigManager

    manager: Any = ConfigManager(str(tmp_path / "config.toml"))
    recorder = DepthRecordingRLock()
    manager._lock = recorder
    try:
        yield manager, recorder
    finally:
        timer = manager._save_timer
        if timer is not None:
            timer.cancel()


# --------------------------------------------------------------------------- (C) the last_error input


class RaisingProvider:
    def __init__(self, error: Exception) -> None:
        self.error = error

    def send(self, event: Any) -> bool:
        raise self.error


class FailingProvider:
    def send(self, event: Any) -> bool:
        return False


class BarkAnsweringProvider:
    """The real Bark provider handling a canned HTTP answer, so its ``send`` needs no network."""

    def __init__(self, config: Any, status_code: int, message: str) -> None:
        from ai_intervention_agent.notification_providers import (
            BarkNotificationProvider,
        )

        self.real = BarkNotificationProvider(config)
        self.status_code = status_code
        self.message = message

    def send(self, event: Any) -> bool:
        answer = SimpleNamespace(
            status_code=self.status_code,
            json=lambda: {"message": self.message},
            text=self.message,
        )
        return bool(self.real._handle_response(event, answer))


def last_error(manager: Any, notification_type: NotificationType) -> str | None:
    value = manager._stats["providers"][notification_type.value]["last_error"]
    assert value is None or isinstance(value, str)
    return value


def fail_once(
    notification_type: NotificationType,
    provider: Any | None,
    *,
    metadata: dict[str, Any] | None = None,
) -> str | None:
    """One failed send through a real ``NotificationManager``: what it kept as ``last_error``."""
    manager = _make_manager()
    if provider is not None:
        manager._providers[notification_type] = provider
    event = _make_event(types=[notification_type], metadata=dict(metadata or {}))
    assert manager._send_single_notification(notification_type, event) is False
    return last_error(manager, notification_type)


def bark_manager(status_code: int, *, debug: bool, message: str = "rejected") -> Any:
    """A real manager whose Bark provider answers ``status_code`` and ``message`` to every send."""
    manager = _make_manager()
    manager.config.debug = debug
    manager._providers[NotificationType.BARK] = BarkAnsweringProvider(
        manager.config, status_code, message
    )
    return manager


# =========================================================================== (A) line references


class TestLineReferenceScanner:
    NAMES = frozenset({"server_feedback.py", "system.py", "app.js", "main.css"})

    @pytest.mark.parametrize(
        "text",
        [
            "see `server_feedback.py:206` for the loop",
            "src/ai_intervention_agent/server_feedback.py:206-210",
            "i18n.py:103-105 is not a repo file here but app.js:538 is",
            "web_ui_routes/system.py L445-489 had no coverage",
            "main.css L7475 / L7485",
            "app.js line 538 holds it",
            "app.js lines 538",
            "app.js \u7b2c 538 \u884c",
            "app.js\u7b2c538\u884c",
            "app.js \u884c 538",
            "app.js, line 538",
            "\u89c1server_feedback.py:206\u884c",
            "\u89c1app.js L538",
        ],
    )
    def test_a_citation_of_a_source_line_is_found(self, text: str) -> None:
        assert line_references(text, self.NAMES)

    @pytest.mark.parametrize(
        "text",
        [
            "app.js",
            "app.js alone is a name",
            "http://localhost:8080/api",
            "host.example.com:443",
            "unknown.py:12 is not a file of the repo",
            "server_feedback.py: no digits",
            "version 1.9.1 at 12:30",
            "the `app.js#L12` anchor of a permalink",
            "app.js has 12 lines",
            "an L7475 with no file before it",
            "myapp.js:12 is another file",
        ],
    )
    def test_text_that_is_not_a_citation_is_left_alone(self, text: str) -> None:
        assert line_references(text, self.NAMES) == []

    def test_a_fence_opened_as_a_code_reference_is_found_whatever_the_file(
        self,
    ) -> None:
        text = "text\n\n```1517:1534:packages/vscode/webview-ui.js\ncode\n```\n"
        assert line_references(text, frozenset()) == [
            (3, "```1517:1534:packages/vscode/webview-ui.js")
        ]
        assert line_references("```js\ncode\n```\n", frozenset()) == []
        assert line_references("```python title=x\ncode\n```\n", frozenset()) == []

    def test_the_line_and_the_text_are_reported(self) -> None:
        text = "one\ntwo `app.js:538`\nthree"
        assert line_references(text, self.NAMES) == [(2, "app.js:538")]

    def test_the_same_citation_is_reported_once(self) -> None:
        assert len(line_references("app.js:538 app.js:538", self.NAMES)) == 1


class TestVendoredFilesAreNotRead:
    @pytest.mark.parametrize(
        "name",
        [
            "src/ai_intervention_agent/static/js/marked.js",
            "src/ai_intervention_agent/static/js/prism.js",
            "src/ai_intervention_agent/static/js/tex-mml-chtml.js",
            "src/ai_intervention_agent/static/js/input/tex/extensions/mhchem.js",
            "src/ai_intervention_agent/static/css/prism.css",
            "packages/vscode/mathjax/tex-mml-svg.js",
            "packages/vscode/lottie/player.js",
            "packages/vscode/marked.min.js",
            "src/ai_intervention_agent/static/js/app.min.js",
        ],
    )
    def test_a_copied_in_or_minified_file_is_skipped(self, name: str) -> None:
        assert not is_ours(name)

    @pytest.mark.parametrize(
        "name",
        [
            "src/ai_intervention_agent/static/js/app.js",
            "src/ai_intervention_agent/static/js/markdown-view.js",
            "src/ai_intervention_agent/static/js/multi_task.js",
            "src/ai_intervention_agent/static/css/main.css",
            "packages/vscode/prism-bootstrap.js",
            "packages/vscode/webview-ui.js",
            "packages/vscode/extension.ts",
            "scripts/ci_gate.py",
        ],
    )
    def test_our_own_files_are_read(self, name: str) -> None:
        assert is_ours(name)


class TestNoSourceLineReferences:
    def test_the_corpus_is_what_the_check_is_about(self) -> None:
        docs = {rel(p) for p in living_docs()}
        files = {rel(p) for p in commented_files()}
        assert len(docs) >= 40
        assert len(files) >= 150
        for name in (
            "docs/workflow.md",
            "scripts/README.md",
            "src/ai_intervention_agent/web_ui.py",
            "src/ai_intervention_agent/config_manager.py",
            "src/ai_intervention_agent/static/css/main.css",
            "packages/vscode/extension.ts",
            "pyproject.toml",
            ".pre-commit-config.yaml",
            "Makefile",
            ".github/workflows/test.yml",
        ):
            assert name in docs | files, name
        assert not any(name.startswith("tests/") for name in files)
        assert not any(name.startswith("docs/code-reviews/") for name in docs)
        assert not any("/marked.js" in name or ".min." in name for name in files)

    def test_no_living_page_and_no_code_comment_cites_a_source_line(self) -> None:
        names = frozenset(Path(name).name for name in repo_files())
        problems = [
            f"{rel(path)}:{line}: {cited}"
            for path in [*living_docs(), *commented_files()]
            for line, cited in line_references(read(path), names)
        ]
        assert not problems, (
            "a line number moves with the next edit; name the function, the constant or the "
            "section instead:\n" + "\n".join(problems)
        )


# =========================================================================== (D) repo paths in docs


class TestPathScanner:
    DOC = REPO / "docs" / "guide.md"
    FILES = [
        "tests/test_a.py",
        "scripts/ci_gate.py",
        "docs/workflow.md",
        "docs/api/index.md",
        ".github/SECURITY.md",
        ".github/workflows/test.yml",
        "src/ai_intervention_agent/static/js/app.js",
        "src/ai_intervention_agent/static/css/main.css",
        "src/ai_intervention_agent/static/css/prism.css",
    ]

    @staticmethod
    def mentions(text: str) -> list[str]:
        return [path for _line, path in path_mentions(text)]

    def test_a_path_in_backticks_is_found_with_its_line(self) -> None:
        assert path_mentions("x\nsee `tests/test_a.py` and `docs/b.md`.") == [
            (2, "tests/test_a.py"),
            (2, "docs/b.md"),
        ]

    def test_a_path_inside_a_command_in_backticks_is_found(self) -> None:
        assert self.mentions("run `uv run pytest tests/test_a.py -q`") == [
            "tests/test_a.py"
        ]

    def test_hidden_github_and_relative_paths_are_found(self) -> None:
        text = "`.github/workflows/test.yml`, `../.github/SECURITY.md`, `./docs/a.md`"
        assert self.mentions(text) == [
            ".github/workflows/test.yml",
            "../.github/SECURITY.md",
            "./docs/a.md",
        ]

    def test_globs_are_found(self) -> None:
        text = "`static/css/*.css`, `docs/**/*.md`, `tests/test_*_r1088.py`"
        assert self.mentions(text) == [
            "static/css/*.css",
            "docs/**/*.md",
            "tests/test_*_r1088.py",
        ]

    @pytest.mark.parametrize(
        "text",
        [
            "tests/test_a.py outside backticks",
            "`config.toml` has no directory",
            "`~/.config/aiia/config.toml` is the user's",
            "`/etc/aiia/config.toml` is absolute",
            "`$HOME/aiia/config.toml` is the user's",
            "`docs/<topic>.md` is a placeholder",
            "`docs/{a,b}.md` is a placeholder",
            "`docs/page` has no file extension",
            "`https://example.com/docs/page.md` is a URL",
            "`./config.toml` is relative to wherever the reader is",
        ],
    )
    def test_text_that_is_not_a_repo_path_is_left_alone(self, text: str) -> None:
        assert self.mentions(text) == []

    def test_fenced_blocks_are_not_read_and_line_numbers_still_match(self) -> None:
        text = (
            "a\n```bash\ncat tests/test_a.py\n```\n`docs/b.md`\n~~~\n`docs/c.md`\n~~~\n"
        )
        assert path_mentions(text) == [(5, "docs/b.md")]

    def test_a_file_of_the_repo_resolves_by_its_path_by_a_glob_and_by_its_tail(
        self,
    ) -> None:
        directories = directory_names(self.FILES)
        for mention in (
            "tests/test_a.py",
            "tests/test_*.py",
            "docs/**/*.md",
            ".github/workflows/test.yml",
            "static/css/*.css",
            "static/js/app.js",
            "css/main.css",
            "./scripts/ci_gate.py",
        ):
            assert resolves(mention, self.DOC, self.FILES, directories) is True, mention

    def test_a_file_the_repo_does_not_have_does_not_resolve(self) -> None:
        directories = directory_names(self.FILES)
        for mention in (
            "tests/test_b.py",
            "tests/test_retry_before_close_*.py",
            "scripts/check_unused_deps.py",
            "static/js/gone.js",
            "docs/missing.md",
        ):
            verdict = resolves(mention, self.DOC, self.FILES, directories)
            assert verdict is False, mention

    def test_a_path_relative_to_the_page_resolves_from_the_page(self) -> None:
        directories = directory_names(self.FILES)
        page = REPO / "docs" / "README.md"
        assert resolves("../.github/SECURITY.md", page, self.FILES, directories)
        missing = resolves("../.github/MISSING.md", page, self.FILES, directories)
        assert missing is False
        outside = resolves("../../x/y.md", page, self.FILES, directories)
        assert outside is False

    def test_a_path_about_somewhere_else_is_not_judged(self) -> None:
        directories = directory_names(self.FILES)
        for mention in (
            "dist/webview-bundle.js",
            "node_modules/pkg/index.js",
            ".vscode/settings.json",
        ):
            verdict = resolves(mention, self.DOC, self.FILES, directories)
            assert verdict is None, mention

    def test_the_directories_are_the_names_in_the_paths(self) -> None:
        assert directory_names(["a/b/c.py", "d.py", ".github/e.md"]) == {
            "a",
            "b",
            ".github",
        }


class TestGitFileListing:
    def test_the_listing_is_the_files_git_knows_and_not_the_ignored_ones(self) -> None:
        files = repo_files()
        assert len(files) > 1000
        for name in (
            "README.md",
            "pyproject.toml",
            "scripts/ci_gate.py",
            ".github/workflows/test.yml",
            "src/ai_intervention_agent/web_ui.py",
        ):
            assert name in files, name
        assert not any(name.startswith(".venv/") for name in files)
        assert not any("/node_modules/" in name for name in files)
        assert all((REPO / name).is_file() for name in files)

    def test_without_git_the_walk_gives_the_same_kind_of_paths(self) -> None:
        walked = walked_files()
        assert "scripts/ci_gate.py" in walked
        assert ".github/workflows/test.yml" in walked
        assert not any(name.startswith((".venv/", ".git/")) for name in walked)
        assert not any(
            "/node_modules/" in name or "/__pycache__/" in name for name in walked
        )


class TestPathsInLivingDocsResolve:
    def test_every_repo_path_a_living_page_names_is_a_file_git_knows(self) -> None:
        files = repo_files()
        directories = directory_names(files)
        problems: list[str] = []
        judged = 0
        for doc in living_docs():
            for line, mention in path_mentions(read(doc)):
                verdict = resolves(mention, doc, files, directories)
                judged += verdict is not None
                if verdict is False:
                    problems.append(f"{rel(doc)}:{line}: `{mention}`")
        assert judged >= 300, judged
        assert not problems, (
            "a page names a file that is not in the repo (renamed, deleted, or never written); "
            "name what exists, or leave the backticks off a path that is only an idea:\n"
            + "\n".join(problems)
        )


# =========================================================================== (B) the lock rationales


class TestTheRecorder:
    def test_it_is_a_working_reentrant_lock_that_counts_depth_by_taker(self) -> None:
        recorder = DepthRecordingRLock()

        def outer() -> None:
            with recorder:
                inner()

        def inner() -> None:
            with recorder:
                pass

        outer()
        assert recorder.acquisitions == [("outer", 1), ("inner", 2)]

        # fully released: another thread can take it
        taken: list[bool] = []

        def grab() -> None:
            taken.append(recorder.acquire(timeout=1))
            recorder.release()

        thread = threading.Thread(target=grab)
        thread.start()
        thread.join()
        assert taken == [True]

    def test_acquire_and_release_count_like_the_with_statement(self) -> None:
        recorder = DepthRecordingRLock()

        def take_twice() -> None:
            recorder.acquire()
            recorder.acquire()
            recorder.release()
            recorder.release()
            recorder.acquire()
            recorder.release()

        take_twice()
        assert recorder.acquisitions == [
            ("take_twice", 1),
            ("take_twice", 2),
            ("take_twice", 1),
        ]

    def test_a_lock_held_by_one_thread_is_not_taken_by_another(self) -> None:
        recorder = DepthRecordingRLock()
        tried: list[bool] = []

        def try_it() -> None:
            tried.append(recorder.acquire(blocking=False))

        with recorder:
            thread = threading.Thread(target=try_it, daemon=True)
            thread.start()
            thread.join(timeout=5)
            # a recorder that ignored ``blocking`` would leave the thread waiting for this very lock
            assert not thread.is_alive(), "acquire(blocking=False) blocked"
        assert tried == [False]
        assert recorder.acquisitions == [
            ("test_a_lock_held_by_one_thread_is_not_taken_by_another", 1)
        ]


class TestTheCallbackLock:
    def test_the_real_lock_is_reentrant(self) -> None:
        import ai_intervention_agent.web_ui as web_ui

        assert isinstance(
            web_ui._FEEDBACK_TIMEOUT_CALLBACK_LOCK, type(threading.RLock())
        )

    def test_registering_the_callback_holds_the_lock_twice_at_once(
        self, web_ui_module: Any, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """The reentry that makes ``RLock`` necessary: the registration function takes the callback
        lock, and takes it again to record the baseline while it still holds it."""
        from ai_intervention_agent.web_ui_config_sync import (
            _ensure_feedback_timeout_hot_reload_callback_registered,
            _sync_existing_tasks_timeout_from_config,
        )

        config = FakeConfig(frontend_countdown=120)
        monkeypatch.setattr(web_ui_module, "get_config", lambda: config)

        _ensure_feedback_timeout_hot_reload_callback_registered()

        recorder = web_ui_module._FEEDBACK_TIMEOUT_CALLBACK_LOCK
        assert recorder.acquisitions == [(REGISTER, 1), (REGISTER, 2)]
        assert config.callbacks == [_sync_existing_tasks_timeout_from_config]
        assert web_ui_module._FEEDBACK_TIMEOUT_CALLBACK_REGISTERED is True
        assert web_ui_module._LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT == 120

    def test_a_second_registration_takes_no_lock(
        self, web_ui_module: Any, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        from ai_intervention_agent.web_ui_config_sync import (
            _ensure_feedback_timeout_hot_reload_callback_registered,
        )

        config = FakeConfig(frontend_countdown=120)
        monkeypatch.setattr(web_ui_module, "get_config", lambda: config)
        _ensure_feedback_timeout_hot_reload_callback_registered()
        recorder = web_ui_module._FEEDBACK_TIMEOUT_CALLBACK_LOCK
        taken = len(recorder.acquisitions)

        _ensure_feedback_timeout_hot_reload_callback_registered()

        assert len(recorder.acquisitions) == taken
        assert len(config.callbacks) == 1

    def test_registering_does_not_sync_the_existing_tasks(
        self, web_ui_module: Any, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """R702: registration records the baseline and leaves the tasks alone; the sync is for a
        real config change."""
        from ai_intervention_agent.web_ui_config_sync import (
            _ensure_feedback_timeout_hot_reload_callback_registered,
        )

        queue = FakeQueue()
        config = FakeConfig(frontend_countdown=120)
        monkeypatch.setattr(web_ui_module, "get_config", lambda: config)
        monkeypatch.setattr(web_ui_module, "get_task_queue", lambda: queue)

        _ensure_feedback_timeout_hot_reload_callback_registered()

        assert queue.updated == []

    def test_the_callback_takes_the_lock_once_and_does_not_nest(
        self, web_ui_module: Any, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        from ai_intervention_agent.web_ui_config_sync import (
            _sync_existing_tasks_timeout_from_config,
        )

        queue = FakeQueue()
        config = FakeConfig(frontend_countdown=150)
        monkeypatch.setattr(web_ui_module, "_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT", 100)
        monkeypatch.setattr(web_ui_module, "get_config", lambda: config)
        monkeypatch.setattr(web_ui_module, "get_task_queue", lambda: queue)

        _sync_existing_tasks_timeout_from_config()

        recorder = web_ui_module._FEEDBACK_TIMEOUT_CALLBACK_LOCK
        assert recorder.acquisitions == [(CALLBACK, 1)]
        assert queue.updated == [150]
        assert web_ui_module._LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT == 150

    def test_an_unchanged_value_takes_the_lock_once_and_syncs_nothing(
        self, web_ui_module: Any, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        from ai_intervention_agent.web_ui_config_sync import (
            _sync_existing_tasks_timeout_from_config,
        )

        queue = FakeQueue()
        config = FakeConfig(frontend_countdown=150)
        monkeypatch.setattr(web_ui_module, "_LAST_APPLIED_AUTO_RESUBMIT_TIMEOUT", 150)
        monkeypatch.setattr(web_ui_module, "get_config", lambda: config)
        monkeypatch.setattr(web_ui_module, "get_task_queue", lambda: queue)

        _sync_existing_tasks_timeout_from_config()

        recorder = web_ui_module._FEEDBACK_TIMEOUT_CALLBACK_LOCK
        assert recorder.acquisitions == [(CALLBACK, 1)]
        assert queue.updated == []


class TestTheConfigManagerLock:
    def test_the_real_lock_is_reentrant(self, tmp_path: Path) -> None:
        from ai_intervention_agent.config_manager import ConfigManager

        manager = ConfigManager(str(tmp_path / "config.toml"))
        assert isinstance(manager._lock, type(threading.RLock()))

    @pytest.mark.parametrize(
        "mutate",
        [
            lambda m: m.set("feedback.frontend_countdown", 31),
            lambda m: m.update({"feedback.frontend_countdown": 32}),
            lambda m: m.update_section("feedback", {"frontend_countdown": 33}),
        ],
        ids=["set", "update", "update_section"],
    )
    def test_saving_from_inside_the_lock_reaches_schedule_save_with_it_held(
        self,
        config_manager: tuple[Any, DepthRecordingRLock],
        mutate: Callable[[Any], None],
    ) -> None:
        """``set`` / ``update`` / ``update_section`` call ``_save_config`` inside ``with self._lock:``;
        it calls ``_schedule_save``, which takes the lock again: a reentry."""
        manager, recorder = config_manager

        mutate(manager)

        scheduled = [
            depth for taker, depth in recorder.acquisitions if taker == "_schedule_save"
        ]
        assert scheduled, recorder.acquisitions
        assert min(scheduled) >= 2, recorder.acquisitions
        assert manager._save_timer is not None

    @pytest.mark.parametrize(
        ("call", "nested", "depth"),
        [
            (lambda m: m.set("feedback.frontend_countdown", 31, save=False), "get", 2),
            (
                lambda m: m.update({"feedback.frontend_countdown": 32}, save=False),
                "get",
                2,
            ),
            (
                lambda m: m.update_section(
                    "feedback", {"frontend_countdown": 33}, save=False
                ),
                "get_section",
                2,
            ),
            (
                lambda m: m.update_section(
                    "feedback", {"frontend_countdown": 34}, save=False
                ),
                "get",
                3,
            ),
            (lambda m: m.get_section("feedback", use_cache=False), "get", 2),
        ],
        ids=[
            "set-reads-through-get",
            "update-reads-through-get",
            "update_section-reads-through-get_section",
            "update_section-reaches-get-through-get_section",
            "get_section-reads-through-get",
        ],
    )
    def test_reading_from_inside_the_lock_takes_it_again(
        self,
        config_manager: tuple[Any, DepthRecordingRLock],
        call: Callable[[Any], object],
        nested: str,
        depth: int,
    ) -> None:
        """Reads re-enter too, and a save is not needed for it: ``set`` and ``update`` call ``get``
        under the lock, ``update_section`` calls ``get_section``, which calls ``get``."""
        manager, recorder = config_manager

        call(manager)

        assert (nested, depth) in recorder.acquisitions, recorder.acquisitions

    def test_a_save_that_is_not_asked_for_never_reaches_schedule_save(
        self, config_manager: tuple[Any, DepthRecordingRLock]
    ) -> None:
        manager, recorder = config_manager

        manager.set("feedback.frontend_countdown", 31, save=False)

        assert "_schedule_save" not in {taker for taker, _ in recorder.acquisitions}
        assert manager._save_timer is None

    def test_the_network_security_setters_write_at_once_and_skip_the_scheduled_save(
        self, config_manager: tuple[Any, DepthRecordingRLock]
    ) -> None:
        manager, recorder = config_manager

        manager.update_network_security_config({"blocked_ips": ["203.0.113.9"]})
        written = manager.config_file.read_text(encoding="utf-8")
        assert "203.0.113.9" in written

        replacement = manager.get_network_security_config()
        replacement["blocked_ips"] = ["203.0.113.10"]
        manager.set_network_security_config(replacement)
        written = manager.config_file.read_text(encoding="utf-8")
        assert "203.0.113.10" in written
        assert "203.0.113.9" not in written

        assert "_schedule_save" not in {taker for taker, _ in recorder.acquisitions}
        assert manager._save_timer is None


# =========================================================================== (C) the last_error input


def classify(value: str | None) -> str | None:
    from ai_intervention_agent.web_ui_routes.system import _classify_last_error

    return _classify_last_error(value)


class TestLastErrorInput:
    """What ``_classify_last_error`` documents as its input, against what a real manager keeps."""

    def test_a_missing_provider_leaves_the_fixed_string(self) -> None:
        value = fail_once(NotificationType.WEB, None)
        assert value == "provider_not_registered"
        assert classify(value) == "not_registered"

    @pytest.mark.parametrize(
        ("error", "expected_class"),
        [
            (TimeoutError("read timed out"), "timeout"),
            (ConnectionRefusedError("Connection refused"), "network_error"),
            (ValueError("boom"), "unknown"),
        ],
        ids=["timeout", "network", "unknown"],
    )
    def test_a_provider_that_raises_leaves_the_class_name_and_the_message(
        self, error: Exception, expected_class: str
    ) -> None:
        value = fail_once(NotificationType.WEB, RaisingProvider(error))
        assert value == f"{type(error).__name__}: {error}"
        assert classify(value) == expected_class

    def test_what_a_raising_provider_leaves_is_cut_at_800_characters(self) -> None:
        value = fail_once(
            NotificationType.WEB, RaisingProvider(RuntimeError("x" * 1000))
        )
        assert value is not None
        assert len(value) == 800
        assert value.startswith("RuntimeError: xxx")

    def test_a_provider_that_only_returns_false_leaves_nothing(self) -> None:
        value = fail_once(NotificationType.WEB, FailingProvider())
        assert value is None
        assert classify(value) is None

    def test_bark_details_are_kept_for_a_test_event_as_the_text_of_a_dict(self) -> None:
        manager = bark_manager(503, debug=False)
        event = _make_event(types=[NotificationType.BARK], metadata={"test": True})

        assert manager._send_single_notification(NotificationType.BARK, event) is False

        value = last_error(manager, NotificationType.BARK)
        assert value is not None
        assert value.startswith("{'status_code': 503, 'detail': ")
        assert classify(value) == "server_error"

    def test_what_bark_leaves_is_cut_at_800_characters_too(self) -> None:
        manager = bark_manager(503, debug=False, message="y" * 2000)
        event = _make_event(types=[NotificationType.BARK], metadata={"test": True})

        assert manager._send_single_notification(NotificationType.BARK, event) is False

        value = last_error(manager, NotificationType.BARK)
        assert value is not None
        assert len(value) == 800
        assert value.startswith("{'status_code': 503, 'detail': ")

    def test_bark_details_are_kept_when_the_config_is_in_debug_mode(self) -> None:
        manager = bark_manager(401, debug=True)
        event = _make_event(types=[NotificationType.BARK], metadata={})

        assert manager._send_single_notification(NotificationType.BARK, event) is False

        value = last_error(manager, NotificationType.BARK)
        assert value is not None
        assert value.startswith("{'status_code': 401, 'detail': ")
        assert classify(value) == "client_error"

    def test_a_bark_failure_of_an_ordinary_event_leaves_no_last_error(self) -> None:
        manager = bark_manager(503, debug=False)
        event = _make_event(types=[NotificationType.BARK], metadata={})

        assert manager._send_single_notification(NotificationType.BARK, event) is False

        assert "bark_error" not in event.metadata
        assert last_error(manager, NotificationType.BARK) is None

    def test_only_bark_reads_the_bark_details_out_of_the_event(self) -> None:
        value = fail_once(
            NotificationType.WEB,
            FailingProvider(),
            metadata={"bark_error": {"status_code": 500, "detail": "x"}},
        )
        assert value is None

    def test_the_docstring_names_the_method_that_writes_last_error(self) -> None:
        from ai_intervention_agent.web_ui_routes.system import _classify_last_error

        doc = _classify_last_error.__doc__ or ""
        for phrase in (
            "_send_single_notification",
            "provider_not_registered",
            "800",
            "status_code",
        ):
            assert phrase in doc, phrase
        assert hasattr(NotificationManager, "_send_single_notification")
        assert not hasattr(NotificationManager, "_send_to_provider")
        assert "_send_to_provider" not in code_text()
