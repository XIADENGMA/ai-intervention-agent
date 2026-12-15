# B-09 diagnosis — `s3_tabs` (a717f5f5 rematrix)

Archived from `/tmp/aiia-f2/b09-diagnosis.md` at evidence land (ledger **16bd**).

**Run:** `/private/tmp/aiia-browser-runs-a717f5f5-rematrix`  
**Summary:** `/tmp/aiia-f2/browser-a717f5f5-rematrix-summary.md`  
**Binary:** `d0cb0d7d…` (same artifact as post-e2e recheck)  
**Harness tip:** `a717f5f5` only changes `s2_live` H-11 check1 — **does not touch `s3_tabs`**.

## Symptom

Both engines fail the only red cell: **B-09** at **31/32** (all other `s3_tabs` rows pass).

| Engine | Failure detail |
|--------|----------------|
| Chromium | **rust** toasts are English; **old** uses zh-TW for bark (`你點開了…`) and shows a zh-TW **config-changed** toast on `aiia_test=0` while rust shows none. |
| WebKit | Same English **rust** bark toasts; **old** is mixed (`true` → zh-TW, `yes` → English); **rust** shows English config-changed on `0` while **old** shows none. |

Logged lines:

- `…/chromium/s3_tabs.log` — B-09 `FAIL` with full rust/old JSON payloads.
- `…/webkit/s3_tabs.log` — same.

B-09 still satisfies its functional `expect()` on both sides (one toast containing `Bark` for `1`/`true`/`yes`, zero for `0`). It fails because `scenario()` requires **`isDeepStrictEqual` on the full recorded toast text arrays** (no `equal` override on this row).

## Not the cause

| Hypothesis | Evidence against |
|------------|------------------|
| `a717f5f5` harness regression | Single-file diff: `tools/browser/s2_live.mjs` only. |
| Bark deep-link bug (`aiia_test` → flag) | Truthy values produce exactly one bark toast on **both** pages; `0` does not set the flag. |
| Wrong binary | Same `d0cb0d7d…` + WASM `39d08a25…` as post-e2e run. |
| Product-only regression vs `bcab38f7` | `bcab38f7` green is a **different build artifact**; `d0cb0d7d` already passed **B-09 32/32** on post-e2e (`browser-cf4d224c-post-e2e-summary.md`) and failed only WebKit H-11 (fixed in `a717f5f5`). |

## Root cause

**Harness state leak: server/oracle UI language drifts away from English before B-09, while the Rust WASM shell stays on the initial `en` render.**

1. **`startPair()`** sets oracle + Rust shell to English once (`oracle.render("en")`, `renderCurrentPage("en")`).
2. **`B-02`** (in `labels`, before `links`) drives `#language-select` through `zh-CN`, `zh-TW`, and back to `en`. That path calls `POST /api/update-language` and **persists `language` in `oracle-state/config.toml`** (same mechanism as **G-12** in `plural()`).
3. **Section order** (`s3_tabs.mjs` `SECTIONS`): `labels` (B-02) → … → **`links` (B-08, B-09)** → … → **`plural` (G-12)**. G-12’s `finally { await shellIn("en") }` restores English **only after** B-09 has already run.
4. **`pair.restart()`** inside `scenario()` does **not** re-render the oracle page or refresh the Rust shell; it only restarts the oracle process with **existing** `oracle-state`.
5. When B-02’s “back to `en`” does not win the race against scenario teardown (or the on-disk config is left on `zh-TW` briefly), **old** pages load **zh-TW** strings for `status.barkTestOpened` and `status.configChangedReload`, while **rust** still serves the **embedded English** shell from step 1.

That yields exactly the observed mismatch: English rust payloads vs zh-TW (or mixed async) old payloads, plus optional extra config-echo toasts on `aiia_test=0`. Same binary **passed** B-09 on post-e2e when B-02 happened to leave `language = "en"` before `links`; **failed** on rematrix when it did not — **order-dependent harness flake**, not an H-11 patch interaction.

## Smallest fix

Re-sync English **at the start of `links()`** (before B-08/B-09), using the same pattern as `plural()`’s `shellIn`:

```javascript
// tools/browser/s3_tabs.mjs — top of links(env), before B-08
await env.pair.oracle.render("en");
const rendered = await renderCurrentPage("en");
env.pair.fresh.state.shells.set("auto", makeShell(rendered.html, rendered.csp, env.pair.version));
```

Optional hardening (not required for minimal fix): extract `shellIn(lang)` shared by `plural()` and `links()`, or call `shellIn("en")` from `pair.restart()` whenever language-sensitive rows follow UI language changes.

**Do not** weaken B-09 by comparing only `/bark/i` unless product explicitly drops verbatim toast parity.

## Verification

```bash
# After patch (accept tree or main — same s3_tabs path)
AIIA_RUST_BINARY=/Users/xiadengma/Downloads/arch/aiia-accept-97fd4bb0/target/debug/ai-intervention-agent \
  AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle-final \
  bash tools/browser/run-all.sh --work /private/tmp/aiia-browser-runs-b09-verify --only s3_tabs
```

Expect: chromium + webkit `s3_tabs` **32/32**, B-09 **pass** on both engines; then re-run full rematrix work dir to clear acceptance.

## Evidence follow-up (16bd)

Isolated **`s3_tabs`** with **links() resync** applied: **`browser-s3-retry.txt`** — chromium **32/32**, webkit **32/32**, **`BROWSER_EXIT:0`** (`/tmp/aiia-f2/browser-s3-retry1.log`).
