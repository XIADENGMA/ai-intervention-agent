# Fetch Retry Backoff: `_FETCH_RETRY_BACKOFF_S` Decision (R314)

**Author**: cycle-32 R314 autonomous loop
**Date**: 2026-06-07
**Status**: Decision recorded — `(0.0, 0.1, 0.25, 0.5, 1.0)` is the locked
constant (see `tests/test_feat_fetch_retry_backoff_decision_r314.py`). R1088
checked this page against the code again: what the sequence retries, the
defaults it is compared with, and the tests it points to.
**Prior art**:
- cycle-30 R301 introduced fine-grained HTTP 5xx subclass classification
  for client retry logic (`docs/code-reviews/cr60.md` §2A)
- cycle-31 R308 established the **decision-three-layer pattern** for CI
  worker tuning (`docs/perf-ci-xdist-r308.md`); R314 is its **2nd
  application** to a new domain: fetch backoff sequence.

---

## TL;DR

The 5-element tuple
`_FETCH_RETRY_BACKOFF_S = (0.0, 0.1, 0.25, 0.5, 1.0)`
in `src/ai_intervention_agent/server_feedback.py` controls the
*retry-before-close* stage of `wait_for_task_completion`. The `finally` block
of that function runs `_settle_unanswered_task()`; when no answer has been
received yet, it re-fetches the task once per element (`_fetch_result()`:
`GET /api/tasks/<id>`, 2 s timeout per attempt), sleeping the listed number of
seconds before each attempt, and stops at the first attempt that returns the
answer. Only when all five attempts come back empty does it close the orphan
task on the Web UI (`_close_orphan_task_best_effort`: `POST
/api/tasks/<id>/close`). The stage exists to rescue an answer that was submitted
but did not reach the waiting call through SSE or polling, instead of closing
the task and handing the AI a resubmit prompt. The sequence is **not
arbitrary** — each element is sized for one class of transient failure of that
re-fetch:

| Idx | Backoff | Covers |
|---|---|---|
| 0 | **0.0s** (immediate) | Single TCP RST / connection reset on a reused keep-alive connection |
| 1 | **0.1s** | DNS TTL jitter (< 100ms typical resolver cache flush) |
| 2 | **0.25s** | TLS renegotiation (200–800ms when SNI / SAN rotation) |
| 3 | **0.5s** | Kubernetes mesh evict reconnect (< 1s pod restart) |
| 4 | **1.0s** | Cellular network handoff (300–1500ms WiFi ↔ LTE) |

How to read the table: it is the design intent of R314, not a measurement —
the project collects no telemetry, so no field data stands behind any number on
this page. The fetch goes to `http://<web_ui.host>:<web_ui.port>`
(`get_target_base_url`), the Web UI on this machine unless `web_ui.host` names
another one, so for the default setup the first rows (a reset connection, a Web
UI that is busy or restarting for a moment) are the ones that matter and the
DNS / TLS / handoff rows only apply to a Web UI reached over a real network.

**Total upper-bound wait** ≈ **1.85s** (excluding each request's own
2s HTTP timeout). With `feedback.backend_max_wait` defaulting to 600s, this
retry budget consumes **< 1% of the wait window**.

---

## Why exactly 5 retries (not 3, not 7)?

**3 retries is too few**:
- Cellular handoff alone takes 1–1.5s in normal conditions
- 3 retries (0/0.1/0.25) = 0.35s total — covers neither handoff nor
  mesh evict
- A schedule that ends before 0.5s gives up on anything slower than a
  connection reset

**7+ retries is over-engineering**:
- Beyond 2s of waiting, the network usually has fundamental issues
  (process died / network partition / TLS expiry) — additional retries
  hit diminishing returns
- 7 retries (0/0.1/0.25/0.5/1.0/2.0/4.0) = 7.85s — at this point you
  should fail fast and let the higher-level supervisor restart, not
  silently burn the timeout budget

**5 retries is the sweet spot**:
- Catches **typical** transient jitter (DNS / TLS / mesh / handoff)
- Fails fast enough to surface persistent failures within 2s
- Aligns with cellular handoff worst case (1.5s) + safety margin

---

## Why exponential-ish (0.1 / 0.25 / 0.5 / 1.0) instead of linear?

Linear backoff `(0, 0.1, 0.2, 0.3, 0.4)` would total 1.0s but
**cluster** retries in the first 200–400ms window — exactly when a
**TLS renegotiation** (~250ms typical) is in progress. We'd waste 2–3
retries on the same in-flight handshake.

Exponential-ish `(0, 0.1, 0.25, 0.5, 1.0)` spreads retries to cover
**distinct** failure classes:
- 0–100ms: DNS / RST recovery
- 250ms: TLS settlement
- 500ms: mesh / pod restart
- 1000ms: cellular handoff

Each retry attempts a **new** network condition rather than re-probing
the same in-flight failure.

---

## Why `0.0s` as the first element (not `0.05s`)?

A 0s "retry" is not a wait — it's an **immediate second look** within the
same event-loop tick. The wait loop has just ended, so the answer may already
be in place (the page submitted it a moment before the SSE stream or the
poll could carry it), and the connection the poll used may be a keep-alive
connection that the other side has closed in the meantime (**TCP RST**,
HTTP/1.1 keep-alive timeout race). The first `GET` of this stage may hit
the closed socket; the second one opens a fresh connection.

---

## Why a `tuple[float, ...]` (immutable) instead of a list?

```python
_FETCH_RETRY_BACKOFF_S: tuple[float, ...] = (0.0, 0.1, 0.25, 0.5, 1.0)
```

- **Immutability** prevents accidental mutation during a request
  lifecycle (e.g. test fixtures monkey-patching the list in place
  would persist across tests under `--dist=loadfile`)
- Signals "read-only constant" intent to type-checkers and reviewers

Tests can still monkey-patch by re-binding the module attribute (several of
them do, with `(0.0,)`, so that a failing fetch does not sleep for 1.85s):

```python
monkeypatch.setattr(
    "ai_intervention_agent.server_feedback._FETCH_RETRY_BACKOFF_S",
    (0.0, 0.01)  # fast test variant
)
```

---

## Re-tune triggers

The R314 invariant locks this constant. If any of the following
conditions change, re-run benchmarks and update both the constant and
this doc:

1. **`feedback.backend_max_wait` default** changes by >2× (currently 600s,
   retry budget is < 1%)
2. **HTTP request timeout** changes from 2s (affects total wait math)
3. **Reports of lost answers** — a user submitted in the page and the AI still
   got a resubmit prompt — that the logs trace to this stage giving up too early
4. **Network stack** materially changes (e.g. HTTP/3, QUIC adoption
   shifts the dominant transient failure class)

---

## Cross-references

- Constant: `_FETCH_RETRY_BACKOFF_S` in `src/ai_intervention_agent/server_feedback.py`
- Consumer: `_settle_unanswered_task` (nested in `wait_for_task_completion`
  in the same file), which retries `_fetch_result` and then, if still empty,
  calls `_close_orphan_task_best_effort`
- Tests:
  - `tests/test_wait_completion_survives_client_close_r685.py` (the retry-before-close
    stage rescues an answer with a rebuilt HTTP client)
  - `tests/test_wait_cancel_cleanup_r775.py`,
    `tests/test_wait_completion_deadline_extension_r689.py`,
    `tests/test_sse_stream_closes_before_completion_r887.py` (they run the same
    stage with the sequence shortened to `(0.0,)`)
  - `tests/test_feat_fetch_retry_backoff_decision_r314.py` (this
    decision doc invariant)
- Lineage:
  - **R308** (cr61) — CI xdist worker tuning decision (decision-three-
    layer pattern 1st app)
  - **R314 (this)** — fetch retry backoff decision (decision-three-
    layer pattern 2nd app)
