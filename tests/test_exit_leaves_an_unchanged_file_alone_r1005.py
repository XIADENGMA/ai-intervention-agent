"""Exit must not rewrite a config file this process did not change.

``shutdown()`` used to call ``force_save()`` every time. Short or legacy configs picked up
default keys in memory, so exit expanded them on disk and tripped reloads. ``shutdown()`` now
only flushes pending debounced writes or keys not yet saved. Explicit ``force_save()`` still
writes the full in-memory config.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
DOCS = REPO_ROOT / "docs"


class TestTheDocsSayIt:
    @pytest.mark.parametrize(
        ("name", "said", "gone"),
        [
            (
                "configuration.md",
                "When the agent exits, it writes only a change that had not been saved yet",
                "rewrites the file on exit",
            ),
            (
                "configuration.zh-CN.md",
                "进程退出时只写还没来得及保存的修改，没有改动就不碰文件",
                "产品进程退出时会把填满默认值的配置写回文件",
            ),
        ],
    )
    def test_the_configuration_guide(self, name: str, said: str, gone: str) -> None:
        text = (DOCS / name).read_text(encoding="utf-8")

        assert said in text
        assert gone not in text
