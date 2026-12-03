"""Record the two lines that a read-only install makes `service_manager` say once.

`test_read_only_warnings_are_said_once_r1054.py` and `test_read_only_package_dir_r755.py` block the
`logs` folder or the log file of the Web UI and count how the logger of `service_manager` routes
the lines: a WARNING for the first failure of a cause, DEBUG after. The routing is the job of the
logger and is recorded by `logging_pipeline`. What the call sites add is the cause and the text.
They are recorded here, for a folder that cannot be made and for a log file that cannot be
opened, because the second one is in no other vector.

The text holds the operating system error, so the cases use the two errors that every system
gives for the same block: a file where the folder should be (`EEXIST`) and a folder where the log
file should be (`EISDIR`). The temporary folder is written `{dir}`.

Run from the repository root:

    PYTHONPATH=src python tools/golden/vectors/service_gap_warnings_once.py
"""

from __future__ import annotations

import shutil
import subprocess
import tempfile
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock, patch

from _util import isolate_config, write_vectors

isolate_config()

from ai_intervention_agent import service_manager  # noqa: E402
from ai_intervention_agent.service_manager import ServiceManager, WebUIConfig  # noqa: E402

PORT = 18755


def written(text: str, root: Path) -> str:
    """`text` with the temporary folder named `{dir}`."""
    return text.replace(str(root), "{dir}")


def warnings_of(mock: MagicMock, root: Path) -> list[dict[str, str]]:
    return [
        {"cause": written(call.args[0], root), "text": written(call.args[1], root)}
        for call in mock.call_args_list
    ]


def start_with_package_dir(package_dir: Path) -> MagicMock:
    """`start_with_package_dir` of the Python tests: a start with a stand-in for the process."""
    process = MagicMock()
    process.pid = 4242
    ServiceManager._instance = None
    try:
        with (
            patch.object(service_manager, "_is_port_available", return_value=True),
            patch.object(
                service_manager, "health_check_service", side_effect=[False, True]
            ),
            patch.object(service_manager, "NOTIFICATION_AVAILABLE", False),
            # The start lock is not the subject, and it would sit in the config folder of the user.
            patch.object(service_manager, "_start_lock_file", return_value=None),
            patch.object(
                service_manager.subprocess, "Popen", return_value=process
            ) as popen,
        ):
            service_manager.start_web_service(
                WebUIConfig(host="127.0.0.1", port=PORT), package_dir
            )
    finally:
        ServiceManager._instance = None
    return popen


def logs_folder_blocked(root: Path) -> dict[str, Any]:
    """A file where the `logs` folder should be: `_get_web_ui_log_path` gives up."""
    folder = root / "folder"
    folder.mkdir()
    (folder / "logs").write_text("not a folder", encoding="utf-8")
    with patch.object(service_manager.logger, "warning_once") as warned:
        results = [service_manager._get_web_ui_log_path(folder) for _ in range(2)]
    return {
        "results": [None if path is None else str(path) for path in results],
        "warnings": warnings_of(warned, root),
    }


def log_file_blocked(root: Path) -> dict[str, Any]:
    """A folder where the log file should be: the open fails, and the Web UI starts anyway."""
    package = root / "package"
    package.mkdir()
    (package / "web_ui.py").write_text("", encoding="utf-8")
    (package / "logs" / "web_ui.log").mkdir(parents=True)
    with patch.object(service_manager.logger, "warning_once") as warned:
        popens = [start_with_package_dir(package) for _ in range(2)]
    return {
        "warnings": warnings_of(warned, root),
        "started": [popen.call_count for popen in popens],
        "stderr_is_devnull": [
            popen.call_args.kwargs["stderr"] == subprocess.DEVNULL for popen in popens
        ],
    }


def main() -> None:
    root = Path(tempfile.mkdtemp(prefix="aiia-warnings-once-")).resolve()
    try:
        data = {
            "logs_folder_blocked": logs_folder_blocked(root),
            "log_file_blocked": log_file_blocked(root),
        }
    finally:
        shutil.rmtree(root, ignore_errors=True)
    write_vectors("service_gap_warnings_once", data)


if __name__ == "__main__":
    main()
