"""Two checkouts on one machine can run the extension-host tests at the same time.

The test config gave every run the same user-data dir. VS Code keeps the user settings there, and
the config writes ``serverUrl`` into that file when it loads. A second run changed the setting of
the window of the first run. The extension of the first run then talked to the port that the second
run wrote, and a test that waits for a stream failed with ``3 !== 5``. Writing the same value into
the file in the middle of the test gives the same failure; without the write the test passes.

Each checkout has its own user-data dir now. These tests load the real config file with a stand-in
for ``@vscode/test-cli`` and check where each checkout points VS Code.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
from collections.abc import Callable, Iterator
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
TEST_CONFIG = REPO_ROOT / "packages" / "vscode" / ".vscode-test.mjs"

PREFIX = "/tmp/aiia-vscode-user-data-"
PORT_THAT_REFUSES = "http://127.0.0.1:9"
OTHER_SERVER = "http://127.0.0.1:56957"
SERVER_URL_KEY = "ai-intervention-agent.serverUrl"
# macOS refuses a socket path of 104 bytes or more. VS Code puts "<version>-main.sock" in the dir.
SOCKET_NAME = "/1.110-main.sock"
SOCKET_PATH_LIMIT = 104

pytestmark = pytest.mark.skipif(
    shutil.which("node") is None, reason="node runtime unavailable"
)


def _make_checkout(root: Path, name: str) -> Path:
    """A checkout with the real config and a stand-in for the package it imports."""
    checkout = root / name
    package = checkout / "node_modules" / "@vscode" / "test-cli"
    package.mkdir(parents=True)
    (package / "package.json").write_text(
        json.dumps(
            {"name": "@vscode/test-cli", "type": "module", "exports": "./index.js"}
        ),
        encoding="utf-8",
    )
    (package / "index.js").write_text(
        "export const defineConfig = (config) => config;\n", encoding="utf-8"
    )
    folder = checkout / "packages" / "vscode"
    folder.mkdir(parents=True)
    shutil.copy(TEST_CONFIG, folder / ".vscode-test.mjs")
    return folder


def _load_user_data_dir(folder: Path) -> Path:
    """Load the config of ``folder`` with Node and return the dir it gives to VS Code."""
    script = (
        "const config = (await import(process.argv[1])).default;"
        "console.log(JSON.stringify(config.launchArgs));"
    )
    result = subprocess.run(
        [
            shutil.which("node") or "node",
            "--input-type=module",
            "-e",
            script,
            (folder / ".vscode-test.mjs").as_uri(),
        ],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    assert result.returncode == 0, result.stderr
    assert result.stderr == ""
    args = json.loads(result.stdout)
    assert len(args) == 1
    match = re.fullmatch(
        r"--user-data-dir=(/tmp/aiia-vscode-user-data-[0-9a-f]{8})", args[0]
    )
    assert match, args
    return Path(match.group(1))


def _server_url(directory: Path) -> str:
    settings = json.loads(
        (directory / "User" / "settings.json").read_text(encoding="utf-8")
    )
    return settings[SERVER_URL_KEY]


@pytest.fixture
def load(tmp_path: Path) -> Iterator[Callable[[str], tuple[Path, Path]]]:
    """``load(name)`` makes a checkout and returns its folder and its user-data dir.

    The dirs that the config made are removed when the test ends.
    """
    made: list[Path] = []

    def load_checkout(name: str) -> tuple[Path, Path]:
        folder = _make_checkout(tmp_path, name)
        directory = _load_user_data_dir(folder)
        made.append(directory)
        return folder, directory

    yield load_checkout
    for directory in made:
        shutil.rmtree(directory, ignore_errors=True)


class TestEachCheckoutHasItsOwnUserDataDir:
    def test_two_checkouts_get_two_dirs(self, load) -> None:
        _first, first_dir = load("first")
        _second, second_dir = load("second")
        assert first_dir != second_dir
        assert str(first_dir).startswith(PREFIX)
        assert str(second_dir).startswith(PREFIX)

    def test_a_checkout_gets_the_same_dir_every_time(self, load) -> None:
        folder, first_dir = load("first")
        assert _load_user_data_dir(folder) == first_dir

    def test_every_dir_starts_with_the_port_that_refuses(self, load) -> None:
        _first, first_dir = load("first")
        _second, second_dir = load("second")
        assert _server_url(first_dir) == PORT_THAT_REFUSES
        assert _server_url(second_dir) == PORT_THAT_REFUSES

    def test_a_run_does_not_touch_the_settings_of_another_checkout(self, load) -> None:
        first, first_dir = load("first")
        _second, second_dir = load("second")
        # The test of the second run points serverUrl at its own fake Web UI.
        (second_dir / "User" / "settings.json").write_text(
            json.dumps({SERVER_URL_KEY: OTHER_SERVER}), encoding="utf-8"
        )
        # The first checkout starts another run. It writes into its own dir only.
        assert _load_user_data_dir(first) == first_dir
        assert _server_url(first_dir) == PORT_THAT_REFUSES
        assert _server_url(second_dir) == OTHER_SERVER

    def test_the_socket_path_stays_far_below_the_limit_of_macos(self, load) -> None:
        _first, first_dir = load("first")
        assert len(str(first_dir) + SOCKET_NAME) < SOCKET_PATH_LIMIT - 40
