"""Global pytest helpers.

The Python product is gone, and so are the fixtures that isolated its config file, loggers and
singletons. The tests that stay read files and run scripts, and none of them needs that setup.
One helper stays, because tests/test_pytest_9_1_compat_r763.py checks it.
"""

from __future__ import annotations

import logging
from collections.abc import Callable


def snapshot_global_log_levels() -> Callable[[], None]:
    """Record the levels of the root logger, its handlers and werkzeug.

    Return the function that puts them back.
    """
    root = logging.getLogger()
    werkzeug = logging.getLogger("werkzeug")
    root_level = root.level
    werkzeug_level = werkzeug.level
    handler_levels = [(handler, handler.level) for handler in root.handlers]

    def restore() -> None:
        root.setLevel(root_level)
        werkzeug.setLevel(werkzeug_level)
        for handler, level in handler_levels:
            handler.setLevel(level)

    return restore
