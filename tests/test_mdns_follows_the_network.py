"""``ai.local`` has to keep working after the computer moves to another network.

``zeroconf.Zeroconf()`` binds its sockets and joins the multicast group once, when it is built. It
does not follow a Wi-Fi switch, a cable that is plugged in or out, a new IP address, or a night of
sleep. The record that the Web UI published at start then points to an address the computer no
longer has, or is not answered at all, and ``ai.local`` stays dead until the service restarts.

``MdnsMixin`` now watches the network in a second background thread (``watch_network``) and
publishes again (``_refresh_mdns``): it withdraws the old record, closes that ``Zeroconf`` and builds
a new one for the network it finds then.

What the tests pin:

* the loop: it stays quiet while nothing changes, acts only on a picture that held still for two
  looks, spaces its refreshes, notices sleep with either clock, does not take a slow refresh for
  sleep, retries what did not work with growing gaps up to a cap and never gives up, starts over on a
  new network or a wake, and survives a refresh or a snapshot that raises;
* the publisher: a refresh withdraws before it publishes, publishes the address of the network it
  finds, keeps the settings the service started with, tells the loop whether another try is worth it
  (a missing network, a ``Zeroconf()`` that cannot start and a refused registration are; a bad
  setting is not), says why a try failed only for the first few failures of a run, and closes the
  ``Zeroconf`` it built when the service is already stopping;
* the thread: it starts only when mDNS is on, waits for the first publish, leaves when nothing was
  published, and ``_stop_mdns`` ends it;
* the whole chain on real threads and a fast clock;
* ``run()`` starts it; the setting, the template and both guides say what the code does.

After the cutover the Python publisher is gone. This file keeps the tests of the guides and the default config, which stay.
"""

from __future__ import annotations

from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
DOCS = REPO_ROOT / "docs"


# ---------------------------------------------------------------- setting, template, guides


def _section(text: str, start: str, stop: str) -> str:
    begin = text.index(start)
    end = text.find(stop, begin + len(start))
    return text[begin:] if end == -1 else text[begin:end]


class TestTheSettingAndTheGuidesSayWhatTheCodeDoes:
    @pytest.mark.parametrize(
        "doc", ["configuration.md", "configuration.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_guide_has_a_row_for_the_setting_with_its_default(
        self, doc: str
    ) -> None:
        section = _section(
            (DOCS / doc).read_text(encoding="utf-8"), "### `mdns`", "### "
        )
        rows = [
            line for line in section.splitlines() if line.startswith("| `auto_refresh`")
        ]
        assert len(rows) == 1
        cells = [cell.strip() for cell in rows[0].strip("|").split("|")]
        assert cells[1] == "boolean"
        assert cells[2] == "`true`"

    @pytest.mark.parametrize(
        "doc", ["troubleshooting.md", "troubleshooting.zh-CN.md"], ids=["en", "zh-CN"]
    )
    def test_the_troubleshooting_page_says_it_publishes_again_by_itself(
        self, doc: str
    ) -> None:
        text = (DOCS / doc).read_text(encoding="utf-8")
        marker = "## 5. mDNS"
        section = _section(text, marker, "\n## 6.")
        assert "mdns.auto_refresh" in section
        assert "10" in section

    def test_the_template_says_what_the_setting_does_in_both_languages(self) -> None:
        template = (REPO_ROOT / "config.toml.default").read_text(encoding="utf-8")
        block = _section(template, "[mdns]", "# ───")
        assert "自动重新发布 mDNS" in block
        assert "publish mDNS again" in block
        assert "auto_refresh = true" in block
