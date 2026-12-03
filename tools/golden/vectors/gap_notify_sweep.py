"""Record the inputs of the write-route sweep of `tests/test_write_routes_unusable_values_r797.py`.

That test finds every write route of the Flask app, reads the field names of each handler from
its source with regular expressions, and sends each field with ten values that a caller should
not send: infinity, NaN, an integer of 400 digits, a negative number, a fraction, a flag, `null`,
a list and an object. It asserts that no route answers 5xx. A Rust app has no handler source to
read, so this recorder runs the same discovery on the Python app and writes the result. The
replay in `tests/vectors_gap_notify_sweep.rs` sends the same requests to the Rust app.

One set, `sweep`: `values` (the JSON text of each swept value), `routes` (`method`, `path` and
the sorted `fields`) and `body_ignored` (the routes that get one field name, because their
handler never reads the body).

Run from the repository root:

    PYTHONPATH=src:. python tools/golden/vectors/gap_notify_sweep.py
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.path.insert(0, str(Path(__file__).resolve().parents[3]))

from _util import isolate_config, write_vectors

isolate_config()

import tests.test_write_routes_unusable_values_r797 as t  # noqa: E402
from ai_intervention_agent.web_ui import WebFeedbackUI  # noqa: E402


def main() -> None:
    ui = WebFeedbackUI(
        prompt="r797", task_id="r797-task", auto_resubmit_timeout=0, port=19797
    )
    routes = [
        {"method": method, "path": path, "fields": sorted(fields)}
        for method, path, fields in t._write_routes(ui)
    ]
    data = {
        "sweep": {
            "values": list(t.SWEEP_VALUES),
            "routes": routes,
            "body_ignored": [list(pair) for pair in sorted(t.BODY_IGNORED)],
        }
    }
    write_vectors("gap_notify_sweep", data)


if __name__ == "__main__":
    main()
