"""A local reverse proxy that does not say who the visitor is does not make the visitor this computer.

``trusted_proxy_hops`` (1 or more) tells the Web UI to read the visitor from ``X-Forwarded-For``. A
proxy on this computer connects from ``127.0.0.1`` whoever the visitor is. When such a request carries
other headers of a proxy (``X-Forwarded-Proto``, ``Forwarded``, ``X-Real-IP``) but no usable
``X-Forwarded-For``, the visitor is unknown and the connection address is only the proxy's. That
address used to count as this computer: the token wall let the visitor in, and the routes that start
programs or change settings answered. Neither does now.

Pinned here:

* what hides the visitor, and what does not: a request with no proxy header (a program or a browser on
  this computer), a proxy that does name the visitor, ``trusted_proxy_hops = 0`` (the owner counts the
  proxy's traffic as this computer), and a connection that is not from loopback;
* the token wall asks a hidden visitor for the token, for a request, a page and a stream;
* the routes of ``system.py`` need a loopback address or the token for a hidden visitor, also on a Web
  UI that listens on loopback only;
* the same on real sockets;
* the log line that names the fix.

After the cutover the Python access code is gone. This file keeps the tests of the guides and the default config, which stay.
"""

from __future__ import annotations

from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]


class TestTheGuidesSayIt:
    @pytest.mark.parametrize(
        ("guide", "phrases"),
        [
            (
                "docs/deployment.md",
                [
                    "`X-Forwarded-Proto`, `Forwarded` or `X-Real-IP` but no usable "
                    "`X-Forwarded-For` comes from a proxy that does not say who the visitor is",
                    "treat that visitor as another computer",
                ],
            ),
            (
                "docs/deployment.zh-CN.md",
                [
                    "`X-Forwarded-Proto`、`Forwarded` 或 `X-Real-IP`，却没有可用的",
                    "没有说访问者是谁",
                    "当成另一台电脑",
                ],
            ),
            (
                "docs/configuration.md",
                [
                    "but no usable `X-Forwarded-For` comes from a proxy that does not say who the visitor is",
                    "make the proxy send `X-Forwarded-For`",
                ],
            ),
            (
                "docs/configuration.zh-CN.md",
                [
                    "却没有可用的 `X-Forwarded-For`，说明代理没有说访问者是谁",
                    "请让代理发送 `X-Forwarded-For`",
                ],
            ),
        ],
        ids=["deployment", "deployment-zh-CN", "configuration", "configuration-zh-CN"],
    )
    def test_the_guide_says_what_happens(self, guide: str, phrases: list[str]) -> None:
        flat = " ".join((REPO_ROOT / guide).read_text(encoding="utf-8").split())

        for phrase in phrases:
            assert phrase in flat, phrase

    def test_the_default_config_says_it_in_both_languages(self) -> None:
        text = (REPO_ROOT / "config.toml.default").read_text(encoding="utf-8")

        assert "却没有可用的 X-Forwarded-For，说明代理没有说访问者是谁" in text
        assert (
            "but no usable X-Forwarded-For comes from a proxy that does not say who the"
            in text
        )
