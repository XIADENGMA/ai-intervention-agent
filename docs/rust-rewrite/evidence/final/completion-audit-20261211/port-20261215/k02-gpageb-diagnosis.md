# Chromium `g_page_b` K-02 unallowed 1 — diagnosis

Archived from `/tmp/aiia-f2/k02-gpageb-diagnosis.md` at evidence land (ledger **16bm**).

**Written:** 2026-12-16T17:34+08:00  
**Trigger:** Rematrix2 chromium `g_page_b` scored **104/104** and printed one unallowed K-02 error. Historic ledger **14** required **K-02 unallowed 0**.  
**Constraint:** Do **not** loosen K-02. Do **not** add a harness allow for this line without evidence that the line is provoked on purpose.

**Evidence (read this turn):**
- Rematrix2 work log `/private/tmp/aiia-browser-runs-h05-fix-rematrix2/chromium/g_page_b.log`
- Rematrix2 wrapper `/tmp/aiia-f2/browser-h05-fix-rematrix2.log` (`BROWSER_EXIT:0`, END `2026-12-16T04:26:07Z`)
- Rematrix2 WebKit work log `/private/tmp/aiia-browser-runs-h05-fix-rematrix2/webkit/g_page_b.log`
- Rematrix3 work log `/private/tmp/aiia-browser-runs-h05-fix-rematrix3/chromium/g_page_b.log`
- Rematrix3 wrapper `/tmp/aiia-f2/browser-h05-fix-rematrix3.log` (START `2026-12-16T06:35:21Z`; last wrapper write `2026-12-16 16:13:58 +0800`; **no** `BROWSER_EXIT` yet)
- Rematrix3 WebKit `s10_theme.log` (suite later died; see rematrix3 completeness)
- Historic K-02 0: archived `run-all.txt` files listed below, plus prior rematrix wrappers on this disk
- Harness policy: `tools/browser/README.md` K-02; `tools/browser/g_page_b.mjs`; `tools/browser/s2_live.mjs`; `tools/ui-dev/lib.mjs` (`noiseText`, K-02 exit printer); `tools/browser/run-all.sh`
- Prior rematrix2 K-02 scan: `/tmp/aiia-f2/rematrix2-k02-scan.md`

---

## Verdict

| Hypothesis | Likelihood | Evidence |
| --- | --- | --- |
| **Chromium / host network-stack flake** | **Confirmed** | One line, one rematrix, one engine. Same script, binary, WASM, page version, 8 Rust pages, and 9 allowed lines on rematrix3, with K-02 **0**. Earlier complete rematrices on this disk also recorded chromium `g_page_b` K-02 **0**. WebKit rematrix2 `g_page_b` K-02 **0**. All 104 checks passed. Disk search finds the Chromium error only on that one work log (plus later diagnosis notes). |
| **Rust product SSE / copy-page regression** | **Rejected** | Rematrix2 and rematrix3 used the same accept HEAD `cf4d224c`, binary `d0cb0d7d…`, and WASM `39d08a25…`. Page version `aa315d1686de`. Every copy, timer, tab, submit, language, markup, and held-locale check passed. The console line is Chromium `net::ERR_NETWORK_IO_SUSPENDED`, not an HTTP 4xx/5xx from `/api/events`. |
| **Harness K-02 allow-list gap** | **Rejected for this miss** | `g_page_b.mjs` never cuts, aborts, or 503s `/api/events`. README requires a failed-request allowance to name a failure the test makes. `s2_live.mjs` allows `net::ERR_* @ /api/events` only because those sections cut the stream. Rematrix3 recorded the same 9 allowed lines and no unallowed line, so the current allow list is sufficient when the flake does not fire. |

**Classification:** **flake**. The rematrix2 miss is a one-shot Chromium console error on the long-lived `/api/events` stream after network IO suspend. It is not a product defect and not a missing K-02 allowance.

**Acceptance action:** **rematrix**, not a harness allow.

- Keep K-02 at unallowed **0**. Do not add `ERR_NETWORK_IO_SUSPENDED` or a broad `ERR_* @ /api/events` to `g_page_b.mjs`.
- Rematrix2 is score-green (`34/34`, `BROWSER_EXIT:0`) and K-02-dirty on this one cell. Do not archive it as ledger-14 K-02-clean.
- Rematrix3 chromium `g_page_b` already meets that cell (104/104, K-02 **0**). That isolated cell is enough to refuse a harness allow.
- Rematrix3 as a whole is **not** a historic-clean replacement yet. The wrapper stopped after WebKit `s9_settings` with no `BROWSER_EXIT`. WebKit `s10_theme.log` then ended **51/55** after the browser closed. Full-suite acceptance still needs a complete rematrix whose wrapper reports every Rust-page K-02 line at unallowed **0**, plus full scores.
- `run-all.sh` exits on check score / script status, not on K-02. Acceptance that quotes ledger **14** must read the wrapper K-02 lines, not only `BROWSER_EXIT`.

---

## Failure payload (rematrix2)

Work log mtime **2026-12-16 11:27:10 +0800**. Wrapper:

```text
g_page_b chromium 104/104
  K-02 Rust-page console: 1 errors, 0 warnings and 0 page errors that no check allowed; 9 lines allowed; 8 Rust pages
```

Work log tail:

```text
104 of 104 checks pass. Report: /private/tmp/aiia-browser-runs-h05-fix-rematrix2/chromium/g_page_b/report.json
K-02 not allowed x1: error: Failed to load resource: net::ERR_NETWORK_IO_SUSPENDED @ /api/events
K-02 allowed x8 (the contexts of the harness block service workers): warning: Service Worker registration blocked by Playwright
K-02 allowed x1 (the submit section makes the server answer 500 to the send of a task): error: Failed to load resource: the server responded with a status of # (Internal Server Error) @ /api/tasks/gb-sub-old/submit
K-02 Rust-page console: 1 errors, 0 warnings and 0 page errors that no check allowed; 9 lines allowed; 8 Rust pages
```

`report.json`: 104 results, 0 `pass: false`, version `aa315d1686de`. Work-log `FAIL` token: none.

`run-all.sh` copies the last `K-02 ` line into the wrapper and exits on check score / script status. The unallowed K-02 error therefore left `BROWSER_EXIT:0`. Ledger **14** recorded K-02 unallowed **0**, so this cell is a cleanliness miss even though the score matrix is full.

Rematrix2 wrapper K-02: this one cell is the only Rust-page script with unallowed > 0. WebKit `g_page_b` on the same rematrix: **0** unallowed, **11** allowed, **8** Rust pages.

Start load of rematrix2: `load averages: 7.53 5.80 6.11`.

Same rematrix2 start as rematrix3:

- HEAD accept `cf4d224cbd932af55db8b74ad654fe9670aeb7c9`
- harness tip `8506236da8dbecbe6ceb04614eb104ef2f1244be`
- H-05 `36b6f3bbfc5449026bcf74162ce7663550941e20`
- binary `d0cb0d7de19c257cb32929d3ba0a8319a81b017b93b3a47b48434e2c4998e60a`
- WASM `39d08a2524a4242f34802ca46ae563fb32170f89bf2d6e6cac2e27938bbbac93`

---

## Rematrix3 (same cell, later run)

Work log mtime **2026-12-16 15:28:06 +0800**. Wrapper:

```text
g_page_b chromium 104/104
  K-02 Rust-page console: 0 errors, 0 warnings and 0 page errors that no check allowed; 9 lines allowed; 8 Rust pages
```

Work log tail has **no** `K-02 not allowed` line. Allowed lines match rematrix2 exactly: 8× Playwright service-worker block, 1× submit 500 on `/api/tasks/gb-sub-old/submit`. `report.json`: 104 results, 0 fails, version `aa315d1686de`.

`diff -u` of the two chromium `g_page_b` logs is only:

1. the report path
2. the extra rematrix2 `K-02 not allowed` line
3. the K-02 summary (`1 errors` vs `0 errors`)

Size: rematrix2 `14189` bytes, rematrix3 `14092` bytes. The only content delta is the missing unallowed line.

`g_page_b.mjs` SHA-256 `31480ffca1a55bc61f908a4bed8d9a4ccef10a9605860269f3dfb2c4659846b3` on both main and accept copy.

Start load of rematrix3: `load averages: 7.10 5.23 5.12`.

### Rematrix3 completeness (not this cell)

At **2026-12-16T17:34+08:00**:

- Chromium half of rematrix3 is present in the wrapper, including `g_page_b` K-02 **0**.
- WebKit `s1_foundation` through `s9_settings` are present in the wrapper, each K-02 **0**.
- Wrapper last line is WebKit `s9_settings` K-02 **0**. No `BROWSER_EXIT`. No live `run-all` / rematrix3 process.
- `/private/tmp/aiia-browser-runs-h05-fix-rematrix3/webkit/s10_theme.log` mtime **16:14** ends **51 of 55 checks pass**, with `S10-tri-state` / `sprout` / `help` / `teardown` FAIL after `Target page, context or browser has been closed`.

That stall is a rematrix3 completeness fact. It does **not** reopen the chromium `g_page_b` K-02 cell, and it is **not** evidence for a harness allow.

---

## Prior chromium `g_page_b` K-02 on this disk

| Run | Score | K-02 unallowed | Allowed | Rust pages |
| --- | ---: | ---: | ---: | ---: |
| ledger **14** / `fork-20261214/run-all.txt` | 104/104 | **0** | 9 | 8 |
| `fork-20261214-browser-again/run-all.txt` | 104/104 | **0** | 9 | 8 |
| `fork-20261214-recheck/run-all.txt` | 104/104 | **0** | 9 | 8 |
| `browser-20261214/run-all.txt` | 104/104 | **0** | 9 | 8 |
| `port-20261215/run-all.txt` | 104/104 | **0** | 9 | 8 |
| `port-20261215/browser-recheck.txt` | 104/104 | **0** | 9 | 8 |
| `port-20261215/browser-post-e2e.txt` | 104/104 | **0** | 9 | 8 |
| `/tmp/aiia-f2/browser-97fd4bb0-recheck.log` | 104/104 | **0** | 9 | 8 |
| `/tmp/aiia-f2/browser-cf4d224c-post-e2e.log` | 104/104 | **0** | 9 | 8 |
| `/tmp/aiia-f2/browser-a717f5f5-rematrix.log` | 104/104 | **0** | 9 | 8 |
| `/tmp/aiia-f2/browser-b09-fix-rematrix.log` | 104/104 | **0** | 9 | 8 |
| `/tmp/aiia-f2/browser-f04-fix-rematrix.log` | 104/104 | **0** | 9 | 8 |
| **rematrix2** H-05 post-fix | 104/104 | **1** | 9 | 8 |
| **rematrix3** (cell done) | 104/104 | **0** | 9 | 8 |

The first H-05 rematrix wrapper `/tmp/aiia-f2/browser-h05-fix-rematrix.log` never reached `g_page_b chromium` (it stopped after early chromium suites). Rematrix2 is the H-05 post-fix full matrix.

Disk search for the live work-log occurrence of `ERR_NETWORK_IO_SUSPENDED`: only `/private/tmp/aiia-browser-runs-h05-fix-rematrix2/chromium/g_page_b.log`. Other hits are diagnosis / ledger / status notes copied from that line. No product or harness source mentions the Chromium error.

---

## Why this is not a harness allow

K-02 matches Chromium failed-request lines as `<text> @ <route>` (`noiseText` in `tools/ui-dev/lib.mjs`). An allowance must name the status or network error **and** the route the test makes fail (`tools/browser/README.md`).

`g_page_b.mjs` names two allowances only:

1. submit section HTTP 500 on `/api/tasks/gb-sub-(old|rust)/submit`
2. WebKit notification prompt without a user gesture

It never aborts `/api/events`. `openPair` / `openHeldPair` close contexts after each section, and that close happens on every engine and every rematrix. If teardown of the EventSource always printed `ERR_NETWORK_IO_SUSPENDED`, every chromium `g_page_b` run would show the unallowed line. Historic runs, rematrix2 WebKit, and rematrix3 Chromium show K-02 **0**.

`s2_live.mjs` allows `net::ERR_[A-Z_]+ @ /api/events` because that script cuts or aborts the stream on purpose. Copying that pattern into `g_page_b.mjs` would hide a real stream failure on a suite that does not inject one. That would loosen K-02 without evidence.

K-02 already did its job: the unallowed line was printed and counted. The miss is the host/Chromium event, not a matcher hole.

---

## Why the route is `/api/events`

The Rust page keeps one EventSource on `/api/events` (`crates/aiia-ui-core/src/sse_events.rs`, `EVENTS_PATH`). That request stays open for the life of the page, so a Chromium network-stack suspend reports the failed resource against that path. Other copy-button requests finish before teardown.

`ERR_NETWORK_IO_SUSPENDED` is Chromium net error **-331** (“network IO was suspended”). It is a client network-stack state, not an oracle HTTP answer. A dropped stream can surface as reconnect UI; `g_page_b` does not assert the connection pill, and the copy/locale checks still passed, which fits a brief suspend that did not change the copy path.

The work folders keep oracle homes only; they do not retain a per-request server log that could timestamp the suspend. Timing is therefore inferred from the console line, not from an oracle access log.

---

## Policy for the ledger

1. Keep K-02 at **unallowed 0**. Do not add `ERR_NETWORK_IO_SUSPENDED` (or a broad `ERR_* @ /api/events`) to `g_page_b.mjs`.
2. Treat rematrix2 as **score PASS / K-02 FAIL** on chromium `g_page_b`.
3. Rematrix3 chromium `g_page_b` already reproduced historic K-02 **0** on the same binary and harness. That is enough to close the flake-vs-allow question for this cell.
4. Use a **complete** rematrix for historic-clean browser acceptance only if that rematrix finishes with every Rust-page K-02 line at **0** and full scores. Rematrix3 is not that rematrix yet.
5. Re-triage only if a later complete rematrix repeats the same unallowed line. One rematrix3 clean rerun of this cell is enough to refuse a harness allow today.
6. `run-all.sh` still does not fail the process on K-02. Acceptance that quotes ledger **14** must read the wrapper K-02 lines, not only `BROWSER_EXIT`.
