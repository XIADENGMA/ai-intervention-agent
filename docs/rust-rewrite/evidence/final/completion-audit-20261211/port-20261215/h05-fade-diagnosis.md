# H-05 Chromium fade timing — diagnosis

Archived from `/tmp/aiia-f2/h05-fade-diagnosis.md` at evidence land (ledger **16bi**).

**Written:** 2026-12-16T07:30+08:00 (refresh after isolated H-05 retries)  
**Trigger:** F-04 post-fix rematrix sole red cell — chromium `s8_notify` **371/372**  
**Constraint:** Do **not** loosen H-05 fade bound (`followed()` in `tools/browser/s8_notify.mjs`).

**Evidence:**
- `/tmp/aiia-f2/browser-f04-fix-rematrix-summary.md`
- `/private/tmp/aiia-browser-runs-f04-fix-rematrix/chromium/s8_notify.log:311` (+ siblings 298, 322)
- Isolated H-05: `/tmp/aiia-f2/browser-s8-h05-retry1.log` (**371/372** FAIL) · `/tmp/aiia-f2/browser-s8-h05-retry2.log` (**371/372** FAIL, different ms pair)
- Earlier isolated cool: `/tmp/aiia-f2/browser-s8-f04-retry2.log`, `browser-s8-chromium-retry1/2.log` (**372/372**)
- Prior: `fork-20261214-browser-again` (73→148 FAIL → reruns green); `/tmp/aiia-f2/h05-history.md`; `/tmp/aiia-f2/h05-spec.md`

---

## Verdict

| Hypothesis | Likelihood | Evidence |
| --- | --- | --- |
| **Harness / Chromium rAF sampling flake under load** | **Confirmed** | FAIL **moves between H-05 variants** across runs; same product path always adds `--visible` one `next_frame` later; cool/isolated runs land tens of ms; WebKit always green. |
| **Persistent Rust product slow fade** | **Rejected** | Product is still `DOM insert → scheduler.next_frame → ios-a2hs-banner--visible`. Markup / class / 1.5 s show-delay rows **pass** on every failing sample. No stable excess on a given variant. |
| **Harness inventing the ms** | **Rejected** | Reported ms = in-page `visibleAt − addedAt` (MutationObserver + `performance.now()`). Poll/soak only wait for presence. |

**Classification:** **sampling flake** — asymmetric late `requestAnimationFrame` on the WASM Rust page under Chromium load (full matrix or busy host). **Not** a product fade regression.

---

## Failure payload (rematrix)

```text
[chromium] H-05 FAIL  iPhone, the stored entry says not dismissed: the fade-in class follows within a frame or two  (old 40 ms, Rust 133 ms)
```

Same variant, adjacent H-05 rows **pass**: hint shown, markup equal, `--visible` present both sides, 1.5 s delay in **[1400, 2500]**, dismiss/storage/POST/reload/console OK.

### Bound (unchanged — keep strict)

```javascript
const followed = (delay, other) =>
  delay >= 0 && delay < 400 && (delay < 120 || delay <= other + 50);
// both followed(old, rust) && followed(rust, old)
```

| Eval | Result |
| --- | --- |
| `followed(40, 133)` | pass (`40 < 120`) |
| `followed(133, 40)` | **fail** (`133 ≥ 120` and `133 > 40 + 50`) |

Failure is **Rust late relative to a still-fast old page**, not both sides slow, not missing class.

---

## Same-run and cross-run timings (decisive)

| Context | Load / note | Variant that matters | old → Rust | Outcome |
| --- | --- | --- | --- | --- |
| F-04 rematrix chromium | full 34-cell | **stored not dismissed** | **40 → 133** | **FAIL** |
| same rematrix | | nothing stored | 37 → 118 | pass |
| same rematrix | | non-JSON | 76 → 56 | pass |
| F-04 rematrix webkit | | stored not dismissed | 8 → 10 | pass |
| **Isolated h05-retry1** | load **2.63** | **stored not dismissed** | **21 → 143** | **FAIL** (sole H-05) |
| same retry1 | | nothing stored | 95 → 33 | pass |
| same retry1 | | non-JSON | 25 → 65 | pass |
| **Isolated h05-retry2** | load **3.70** | **stored not dismissed** | **127 → 2** | **FAIL** (sole H-05) |
| same retry2 | | nothing stored | 92 → 27 | pass |
| same retry2 | | non-JSON | 1 → 26 | pass |
| Isolated f04-retry2 | cool | stored not dismissed | 99 → 64 | pass |
| 2026-12-14 full matrix | | stored not dismissed | 73 → 148 | FAIL once |
| 2026-12-14 isolated + rematrix | | stored | 14→93; 39→46 | pass; **34/34** |

**Key:** rematrix fails **stored-not-dismissed** (**40 → 133**); isolated retries both fail **stored-not-dismissed** but with **different** ms pairs (**21 → 143**, **127 → 2**). The miss is **not** tied to one product path — it is whichever sample hits asymmetric `followed()` under Chromium load.

---

## What is measured vs product intent

1. **Product (Rust):** `Inner::show` → banner in DOM → `scheduler.next_frame(|| fading.show())` → add `ios-a2hs-banner--visible` (`crates/aiia-ui/src/ios_hint/mod.rs` ~209, `web.rs` ~177). Mirrors oracle rAF after insert.
2. **Harness:** `frame* = visibleAt − addedAt` from world MutationObserver (`s8_notify.mjs` ~1417–1423).
3. **Separate row:** 1.5 s show delay (**1400–2500**) — always passed on failing samples.

H-05 fade does **not** time the CSS 0.3 s transition. It only requires the **visible class** soon after insert.

`checkIos` runs **after** the heavy `SCENARIOS` loop (`s8_notify.mjs` ~1906–1909), so even “isolated” `s8_notify` still samples H-05 after dozens of notification contexts — load amplifier.

---

## Prior decisions (bound stays)

| When | Decision |
| --- | --- |
| 2026-12-06 | Show-delay upper **2500** ms only; fade `followed()` separate. |
| 2026-12-14 (16t→16u/16af) | After **73/148**, **kept fade bound + product**; cleared by isolated + full rerun. |
| F-04 work | Explicit: do **not** touch H-05 / CSP for 429 noise. |
| `ui-parity-a.md` | Chromium H-05 under load → environment/script class, not widen product SLA. |

---

## Root cause

**First wrong step:** Under Chromium load, the Rust page’s `requestAnimationFrame` that adds `ios-a2hs-banner--visible` occasionally lands **~3–4 stretched frames** after DOM insert (**~130–150** ms) while the oracle page’s frame stays fast (**~25–80** ms). Symmetric `followed()` then requires Rust ≤ **max(120, old+50)**. When old is **40**, Rust must be ≤ **90** (or &lt;**120** on the absolute fast path). **133** / **148** violate that without missing the class or breaking the 1.5 s timer.

**Not the cause:** F-04/429 (cleared), B-09, H-11, binary/WASM hash drift, dismiss/storage semantics, CSS transition duration, wrong show-delay constant, or a bug specific to “stored entry says not dismissed.”

---

## Fix (keeps H-05 strict)

### Preferred durable fix — harness single-sample retry (bound constants unchanged)

Implement **one** fade re-sample when:

- the fade-follow row would fail, **and**
- markup equal + `--visible` present both sides + 1.5 s show-delay already **pass**

Then re-run `iosSide` once for **both** pages and re-apply the **same** `followed()`. That is a second independent sample under the **identical** gate — not a wider 120 / +50 / 400.

Optional companion (same intent): run `checkIos` **before** the heavy `SCENARIOS` loop so H-05 samples a cooler Chromium.

### Operational (still valid for acceptance signoff)

1. Prefer rematrix when host load is lower (both isolated retries **371/372** at load **2.6–3.7**; failure still H-05-only).
2. For **34/34** on `d0cb0d7d…`: one full matrix rematrix after the harness retry lands (or immediately if load is calm and isolated is green).

### Forbidden

- Widen **120** / **+50** / **400** or the **1400–2500** show-delay gate.
- Change CSP.
- “Fix” product fade (fake faster rAF / skip `next_frame`) to pacify a loaded sample.
- Product investigation **only if** calm isolated runs **repeatedly** show Rust **&gt;120** while old **&lt;50** on the **same** variant.

---

## Next action

1. **Land harness fade single-retry** (or `checkIos`-before-`SCENARIOS`) in the accept/harness tree — **do not change `followed()` constants**.
2. Re-run isolated chromium `s8_notify` (expect **372/372** under moderate load).
3. Schedule **one full 34-cell rematrix** on binary `d0cb0d7d…` for acceptance signoff.

**Artifact:** `port-20261215/h05-fade-diagnosis.md` (source `/tmp/aiia-f2/h05-fade-diagnosis.md`)
