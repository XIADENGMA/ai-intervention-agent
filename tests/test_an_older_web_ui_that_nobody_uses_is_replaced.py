"""A Web UI of an older release that nobody uses is stopped and replaced. Every other one is left alone.

The Web UI outlives the MCP process that started it, and every IDE window reuses it. After an
upgrade the old Web UI kept answering, and nothing of the new release reached the person: the
sign-in page, the lease that ends a Web UI nobody uses, the fixes of the page. The way out was to
find the process and stop it by hand.

Now the MCP process asks for the Web UI on its port, sees an older release, looks at its tasks, and
stops it when there is none. Each rule below is a reason not to touch a program:

1. Only a release that is older than this process: not the same one, not a newer one, not one that
   says nothing, not one whose number cannot be read.
2. Only a Web UI on this computer.
3. Only when ``GET /api/tasks`` says, in the shape of this Web UI, that there is no task at all
   (waiting, shown, or answered and not yet forgotten). Anything else is "busy" and is asked
   again at the next call.
4. Only when ``/api/health`` still says the same release at the last look before the stop.
5. Once per port in a process. A Web UI that refuses, or does not go away, is not asked again with
   every tool call.
6. A failure is never an error for the caller: the Web UI is reused, as before this change.
7. ``web_ui.replace_older_web_ui = false`` turns the whole step off: no look at the tasks, no stop.

The Web UI is played by a small server on a real port, and by the real routes of the Web UI on a
real port. ``start_web_service`` and ``keep_web_ui_lease`` are stand-ins: no process starts.

After the cutover the Python product and the page scripts are gone. This file keeps the tests that read files that stay: the page template, the stylesheets, the locales, the guides and the VS Code panel.
"""

from __future__ import annotations

from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parent.parent


# ──────────────────────── the troubleshooting guide ────────────────────────


class TestTheGuidesSayWhatTheCodeDoes:
    SENTENCES = {
        "docs/troubleshooting.md": (
            "the MCP server stops it and starts one of its own release",
            "holds no task",
            "A Web UI that you started by hand counts too",
            "Each MCP process does this at most once per port",
            "Set `web_ui.replace_older_web_ui = false` to turn this off",
        ),
        "docs/troubleshooting.zh-CN.md": (
            "MCP 服务会停掉它，再起一个自己这个版本的",
            "没有任何任务",
            "你手动启动的 Web UI 也算",
            "每个 MCP 进程对同一个端口最多这样换一次",
            "要关掉这个行为，设置 `web_ui.replace_older_web_ui = false`",
        ),
    }

    @pytest.mark.parametrize("path", SENTENCES.keys())
    def test_the_guide_names_the_rule(self, path: str) -> None:
        # Without any white space: the guides wrap their lines in the middle of a sentence.
        text = "".join((REPO / path).read_text(encoding="utf-8").split())

        for sentence in self.SENTENCES[path]:
            assert "".join(sentence.split()) in text, f"{path} does not say: {sentence}"

    @pytest.mark.parametrize(
        "path", ["docs/configuration.md", "docs/configuration.zh-CN.md"]
    )
    def test_the_configuration_guide_lists_the_key_twice(self, path: str) -> None:
        """Once for when an edit takes effect, once in the table of the ``web_ui`` keys."""
        text = (REPO / path).read_text(encoding="utf-8")

        assert text.count("replace_older_web_ui") == 2
