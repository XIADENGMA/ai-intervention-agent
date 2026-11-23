# web_ui_lease_keeper

> 英文 signature-only 版本（仅函数 / 类签名速查）：[`docs/api/web_ui_lease_keeper.md`](../api/web_ui_lease_keeper.md)

Lease keeper: the MCP process side of the leases on the Web UI.

``LeaseKeeper.keep(url)`` starts a daemon thread that renews this process's lease on the Web UI
at ``url`` every few seconds. ``LeaseKeeper.release()`` stops the thread and gives the lease back.
The Web UI answers a release with the number of leases that are still alive. The caller uses it to
decide whether to stop a Web UI that it started.

The rules for the leases are in ``web_ui_lease``. A Web UI from an older release has no lease
routes and answers ``404``. The keeper then does nothing for that Web UI until the next ``keep``
call.

``httpx`` is imported when a client is made, not when this module loads, so that the MCP server
does not pay for it before its first tool call.

## 函数

### `_web_ui_client() -> httpx.Client`

A client for plain HTTP to the Web UI, with short timeouts.

It loads no CA certificates and ignores the proxy settings of the environment. A lease call
must not wait for a Web UI that does not answer. When the Web UI is not on this computer,
each request carries ``network_security.api_token``, which such a Web UI asks for.

## 类

### `class _Worker`

### `class LeaseKeeper`

Holds one lease for this process on a Web UI and renews it from a background thread.

#### 方法

##### `__init__(self) -> None`

##### `keep(self, url: str) -> None`

Keep a lease on the Web UI at ``url``. Return at once.

Call it each time the Web UI is known to be up. The first renewal runs at once, so a Web
UI that was just started or restarted gets its lease without delay.

##### `release(self) -> dict[str, Any] | None`

Stop renewing and give the lease back.

Return what the Web UI answered, ``{"status": "ok", "leases": n, "exiting": bool}``.
Return ``None`` when this process holds no lease, or the Web UI did not answer. The call
does nothing the second time.

##### `abandon(self) -> None`

Stop renewing without telling the Web UI. The lease then ends by itself.
