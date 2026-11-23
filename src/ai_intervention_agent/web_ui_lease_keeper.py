"""Lease keeper: the MCP process side of the leases on the Web UI.

``LeaseKeeper.keep(url)`` starts a daemon thread that renews this process's lease on the Web UI
at ``url`` every few seconds. ``LeaseKeeper.release()`` stops the thread and gives the lease back.
The Web UI answers a release with the number of leases that are still alive. The caller uses it to
decide whether to stop a Web UI that it started.

The rules for the leases are in ``web_ui_lease``. A Web UI from an older release has no lease
routes and answers ``404``. The keeper then does nothing for that Web UI until the next ``keep``
call.

``httpx`` is imported when a client is made, not when this module loads, so that the MCP server
does not pay for it before its first tool call.
"""

from __future__ import annotations

__all__ = ["LeaseKeeper"]

import contextlib
import threading
import uuid
from collections.abc import Callable
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from ai_intervention_agent.enhanced_logging import EnhancedLogger
from ai_intervention_agent.runtime_constants import WEB_UI_LEASE_RENEW_SECONDS

if TYPE_CHECKING:
    import httpx

logger = EnhancedLogger(__name__)

_JOIN_SECONDS = 1.0
"""How long ``release`` waits for the renewal thread to end."""


def _web_ui_client() -> httpx.Client:
    """A client for plain HTTP to the Web UI, with short timeouts.

    It loads no CA certificates and ignores the proxy settings of the environment. A lease call
    must not wait for a Web UI that does not answer. When the Web UI is not on this computer,
    each request carries ``network_security.api_token``, which such a Web UI asks for.
    """
    import httpx

    from ai_intervention_agent.web_ui_auth import add_token_to_request

    return httpx.Client(
        transport=httpx.HTTPTransport(verify=False),
        trust_env=False,
        timeout=httpx.Timeout(2.0, connect=0.5),
        event_hooks={"request": [add_token_to_request]},
    )


@dataclass(frozen=True)
class _Worker:
    stop: threading.Event
    wake: threading.Event
    thread: threading.Thread


class LeaseKeeper:
    """Holds one lease for this process on a Web UI and renews it from a background thread."""

    def __init__(
        self,
        *,
        renew_seconds: float = WEB_UI_LEASE_RENEW_SECONDS,
        client_factory: Callable[[], httpx.Client] | None = None,
        holder: str | None = None,
    ) -> None:
        self.holder = holder or uuid.uuid4().hex
        self._renew_seconds = renew_seconds
        self._client_factory = client_factory or _web_ui_client
        # A signal handler runs on the main thread, and it may call ``release`` while that same
        # thread is inside ``keep``. A plain lock would make the process hang on SIGTERM then.
        self._lock = threading.RLock()
        self._worker: _Worker | None = None
        # The Web UI that the thread renews the lease on.
        self._url: str | None = None
        # The Web UI that accepted the last renewal. ``release`` goes there.
        self._leased_url: str | None = None
        # A Web UI that answered 404: it is from a release without leases.
        self._without_leases: str | None = None

    def keep(self, url: str) -> None:
        """Keep a lease on the Web UI at ``url``. Return at once.

        Call it each time the Web UI is known to be up. The first renewal runs at once, so a Web
        UI that was just started or restarted gets its lease without delay.
        """
        with self._lock:
            self._url = url
            self._without_leases = None
            worker = self._worker
            if (
                worker is not None
                and worker.thread.is_alive()
                and not worker.stop.is_set()
            ):
                worker.wake.set()
                return
            stop = threading.Event()
            wake = threading.Event()
            thread = threading.Thread(
                target=self._run, args=(stop, wake), name="web-ui-lease", daemon=True
            )
            self._worker = _Worker(stop, wake, thread)
            thread.start()

    def release(self) -> dict[str, Any] | None:
        """Stop renewing and give the lease back.

        Return what the Web UI answered, ``{"status": "ok", "leases": n, "exiting": bool}``.
        Return ``None`` when this process holds no lease, or the Web UI did not answer. The call
        does nothing the second time.
        """
        with self._lock:
            worker, self._worker = self._worker, None
            url, self._leased_url = self._leased_url, None
        if worker is not None:
            worker.stop.set()
            worker.wake.set()
            if (
                worker.thread is not threading.current_thread()
                and worker.thread.is_alive()
            ):
                worker.thread.join(timeout=_JOIN_SECONDS)
        if url is None:
            return None
        return self._release_at(url)

    def abandon(self) -> None:
        """Stop renewing without telling the Web UI. The lease then ends by itself."""
        with self._lock:
            worker, self._worker = self._worker, None
            self._leased_url = None
        if worker is not None:
            worker.stop.set()
            worker.wake.set()

    def _run(self, stop: threading.Event, wake: threading.Event) -> None:
        client: httpx.Client | None = None
        try:
            client = self._client_factory()
            while not stop.is_set():
                # Clear before the renewal: a ``keep`` call that arrives during it makes the
                # next wait return at once.
                wake.clear()
                self._renew(client, stop)
                wake.wait(self._renew_seconds)
        except Exception as exc:
            logger.debug(f"租约续期线程退出: {exc}")
        finally:
            if client is not None:
                with contextlib.suppress(Exception):
                    client.close()

    def _renew(self, client: httpx.Client, stop: threading.Event) -> None:
        with self._lock:
            url = self._url
            if url is None or url == self._without_leases:
                return
        try:
            response = client.post(f"{url}/api/lease", json={"holder": self.holder})
        except Exception as exc:
            logger.debug(f"续租失败（Web UI 可能没在运行）: {exc}")
            return
        if response.status_code == 404:
            with self._lock:
                self._without_leases = url
            logger.info(f"Web UI 没有租约接口（版本较旧），它不会自己退出: {url}")
            return
        if response.status_code != 200:
            logger.debug(f"续租被拒绝: HTTP {response.status_code}")
            return
        with self._lock:
            if stop.is_set():
                return
            first = self._leased_url != url
            self._leased_url = url
        if first:
            logger.info(f"已向 Web UI 登记租约: {url}")

    def _release_at(self, url: str) -> dict[str, Any] | None:
        try:
            with self._client_factory() as client:
                response = client.post(
                    f"{url}/api/lease/release", json={"holder": self.holder}
                )
        except Exception as exc:
            logger.debug(f"释放租约失败（Web UI 可能已经退出）: {exc}")
            return None
        if response.status_code != 200:
            return None
        try:
            answer = response.json()
        except ValueError:
            return None
        return answer if isinstance(answer, dict) else None
