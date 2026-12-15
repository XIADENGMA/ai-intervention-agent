# F-04 Chromium `s8_notify` 429 — diagnosis

Archived from `/tmp/aiia-f2/f04-429-diagnosis.md` at evidence land (ledger **16bf**).

**Written:** 2026-12-16  
**Scope:** Sole matrix miss on B-09 fix rematrix (`BROWSER_EXIT:1`, 33/34 cells).  
**Evidence:** `/tmp/aiia-f2/browser-b09-fix-rematrix-summary.md`, `/private/tmp/aiia-browser-runs-b09-fix-rematrix/chromium/s8_notify.log` (lines 89, 377–387).  
**Accept tree:** `/Users/xiadengma/Downloads/arch/aiia-accept-97fd4bb0` @ `cf4d224c` (binary `d0cb0d7d…`).

---

## Verdict (classification)

| Hypothesis | Likelihood | Why |
| --- | --- | --- |
| **Harness K-02 / per-scenario console gap** | **High** | K-02 names the route: `/api/get-feedback-prompts` ×3. `s10_theme.mjs` already documents and `explainNoise`s this oracle limit; `s8_notify.mjs` does not. Functional F-04 rows all pass; only the trailing “no console error” predicate fails. |
| **Oracle rate limit (test bench, not external)** | **High** | Local `127.0.0.1` server; default 60 answers/minute on routes without their own limit (`tools/browser/README.md`). Not Bark, not crates.io, not a third-party API. |
| **Load / timing flake** | **Medium** | WebKit `s8_notify` 372/372 on the same run; prior isolated chromium retries passed 372/372 (`decisions.tsv` 2026-12-14). Chromium-only, one long scenario (~9.1 s of waits after dispatch). |
| **Rust product regression (notifications / F-04)** | **Low** | Parity checks for “new task, tab hidden, permission denied” pass: log shape, snapshots (card / title flash / card gone / title back), F-10, F-11. Failure is console-only. |
| **CSP / H-05** | **N/A** | H-05: 37 pass lines, 0 fail, both engines. No CSP change involved. |

**Bottom line:** **Harness accounting for expected oracle 429s on `/api/get-feedback-prompts`**, not a notification logic defect. Do **not** loosen CSP or H-05 bounds. Product change is **not** required for acceptance.

---

## Failure payload

**Check:** `F-04` — `new task, tab hidden, permission denied: no console error or page error in the Rust page`  
**Suite score:** chromium `s8_notify` **371/372**; webkit **372/372**.

```json
{
  "errors": [],
  "console": [
    "Failed to load resource: the server responded with a status of 429 (Too Many Requests)",
    "Failed to load resource: the server responded with a status of 429 (Too Many Requests)",
    "Failed to load resource: the server responded with a status of 429 (Too Many Requests)"
  ]
}
```

**K-02 tail (same log):**

```
K-02 not allowed x3: error: Failed to load resource: the server responded with a status of # (Too Many Requests) @ /api/get-feedback-prompts
K-02 Rust-page console: 3 errors, 0 warnings and 0 page errors that no check allowed; …
```

**What still passed on the same scenario:** init, i18n, log parity (7 entries incl. six `title` ticks), timing within 350 ms, four page snapshots, F-10, F-11. Scenario name in harness: `tools/browser/s8_notify.mjs` SCENARIOS entry `row: "F-04"`, `world: { permission: "denied", hidden: true }`, steps with `wait(500)`, `wait(3000)`, `wait(3600)`, `wait(2000)` after dispatch.

---

## Root cause (first wrong step)

1. The Rust waiting/task app **normally** calls `GET /api/get-feedback-prompts` during startup (three times per load; see `api-usage.md` / `s10_theme.mjs` comment block).
2. The oracle applies a **60/minute** cap on that route when the route has no dedicated limit.
3. `s8_notify` opens **one fresh Rust page per scenario** (46 Rust pages in the run per K-02). By the **11th** scenario (`new task, tab hidden, permission denied`), cumulative prompt traffic plus **extra fetches during the long title-flash waits** produces **three 429 responses** on the Rust page.
4. Chromium logs each failed load as a **console `error`** (“Failed to load resource… 429”).
5. The scenario ends with a check that counts **raw** console errors (`records.rust.errors` from `entry.type === "error"`) **without** subtracting oracle-limit noise (`tools/browser/s8_notify.mjs` ~1231–1232). That path bypasses `explainNoise`, so both **F-04** and **K-02** fail even though notification behavior matched the old page.

**Not the cause:** B-09 (cleared), H-11 (cleared), H-05 fade bound, WASM/binary hash drift on this rematrix.

---

## Smallest safe fix (harness only)

Mirror the scoped pattern already used in `tools/browser/s10_theme.mjs` (~199–236, ~54–63):

1. On each browser **context** used for parity scenarios, attach `context.on("response")` and record `page.limitedPaths` for `status === 429` (same as `s10_theme` `newContext`).
2. After `openRust`, set `rust.logs.page = rust.page` (so `limitedPaths` is visible on the log bundle).
3. Add module-level `explainNoise` for `/api/get-feedback-prompts` with the same `explained` / `noise(logs)` helper as `s10_theme` (counts only as many 429 console lines as that page actually received 429 on that route).
4. In the default branch (~1231–1232), replace raw `records.rust.errors.length` with filtered errors, e.g. count `noise(rust.logs)` during the scenario window—or build `record.errors` from `noise()` over `rust.logs.console` for the step window only, consistent with K-02.

**Do not:** raise oracle limits globally, stub the route for the whole suite (unless a scenario truly needs empty prompts), change notification code, or touch CSP / H-05 timing.

**Optional zero-code confirmation (before merge):** isolated chromium retry (fresh `AIIA_BROWSER_WORK`):

```bash
cd /Users/xiadengma/Downloads/arch/ai-intervention-agent
# same AIIA_ORACLE_* / binary env as rematrix wrapper
export AIIA_BROWSER_WORK=/private/tmp/aiia-browser-s8-f04-retry
node tools/browser/s8_notify.mjs --engine chromium
```

If 372/372 without code change → supports **flake**; harness fix still needed so full-matrix runs do not depend on minute-boundary luck.

---

## Evidence follow-up (16bg)

Isolated **chromium `s8_notify`** on **`d0cb0d7d…`** (**2026-12-15T19:54:40Z**–**20:00:50Z** plus retry 2): **`browser-s8-chromium-retry.txt`** — retries **1** and **2** each **372/372**, **`BROWSER_EXIT:0`**, K-02 **0** unallowed. Logs `/tmp/aiia-f2/browser-s8-chromium-retry1.log`, `browser-s8-chromium-retry2.log`. Classifies **16be** sole **F-04** miss as **load / rate-limit flake** (not reproduced isolated); harness **explainNoise** fix still tracks for stable **34/34**.

---

## Next action

1. **Implement** the `s10_theme`-style `explainNoise` + context 429 tracking in `tools/browser/s8_notify.mjs` on the harness branch (accept tree / `ai-intervention-agent` tools mirror).
2. **Verify:** `node tools/browser/s8_notify.mjs --engine chromium` → 372/372, K-02 Rust-page console **0** unallowed; webkit unchanged 372/372.
3. **Re-run** chromium `s8_notify` inside full matrix or targeted wrapper to flip the sole red cell (**34/34**, `BROWSER_EXIT:0`).
