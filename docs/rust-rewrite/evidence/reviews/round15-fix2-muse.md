# Round 15, part 3 — review of `a9967801`

## 1. Findings

| Rank | ID | Question | file:line | What is wrong | How you know | Class |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | F1 | 2 | `crates/ai-intervention-agent/tests/gap_notify_bark_failure_log.rs:171` | The shared helper claims the remaining reason lets a reader tell a refused connection from a timeout, but it only asserts the common prefix `error sending request`. It asserts neither `Connection refused` nor a timeout text, so the timeout test would also pass for another send failure, such as a cut connection. | The comment at lines 151–153 makes the distinguishing claim; lines 171–175 check only `error sending request`. The distinguishing text is in the source chain appended at `crates/ai-intervention-agent/src/notify/providers/bark.rs:269`. | P3 |
| 2 | F2 | 2 | `crates/ai-intervention-agent/tests/gap_notify_bark_failure_log.rs:11` | The module header counts three provider-line tests plus a fourth engine test, but the file now has five tests: refused, password, timeout, withdrawal, and the engine test. | The test functions are at lines 185, 210, 221, 280, and 316 of the same file. | P3 |

## 2. The seven answers from part 2

- GLM T5, reqwest wording coupling — **Closed.** `from_reqwest` now uses `without_url()` instead of replacing reqwest’s wording.
- GLM T1 and Muse R15-1, password case green without the fix — **Closed.** It is now its own test at `gap_notify_bark_failure_log.rs:210`, with the reason stated at lines 205–208, and the supplied mutation run passes only that test with the fix off.
- GLM T2, explicit `retract` alleged to be a no-op — **Closed.** I agree with the refutation, for the reasons in the Q2 paragraph below.
- Muse R15-3, final sinks and timeout/DNS/TLS cases — **Closed with a new problem.** Timeout and engine-sink tests were added and DNS/TLS are soundly covered by the kind-independent strip (Q1), but F1 and F2 are residual P3 problems in those tests.
- GLM T3 and Muse R15-2, fallback only for Python 3.11+ — **Closed.** The changed documents now state the condition (Q3).
- Muse R15-4, `RUSTC` in section 26 — **Closed.** Both languages now name the `RUSTC` exception and agree with the code (Q3).
- GLM T4, no changelog bullet — **Closed, by reasoned non-action.** The leak was never in a shipped release and `docs/release-checklist.md` step 1 governs when release changelog text is promoted and written.

## 3. Questions

**Q1, the code.** The change is sound. In reqwest 0.13.5, `without_url` only clears `inner.url` (`reqwest-0.13.5/src/error.rs:91`), while `Display` appends ` for url ({url})` solely from that field (lines 300–302), so for the errors that reach the two callers — `request.send()` at `bark.rs:466` and `response.bytes()` at `bark.rs:452` — the new text is the old text minus exactly that suffix. It keeps the kind, the source option, and therefore the source walk behind `is_connect`, `is_timeout`, and kind-based `is_builder` (error.rs lines 96–171, 308–311); `may_have_reached` at `bark.rs:276` is consequently unchanged, and the connect-retry guard at `bark.rs:459` still judges the original error before it is moved, untouched by this diff. The only earlier formatting of a reqwest error in this flow is the client-builder error at `bark.rs:406`, which never reaches `from_reqwest`; reqwest builds those with `Error::new`, whose URL starts as `None` (error.rs lines 33–43), so that path cannot name the Bark address either.

**Q2, the tests.** Apart from F1/F2 they do what they say: the refused, password, timeout, and withdrawal tests capture the provider’s raw log fields and check every captured line for the secrets, the withdrawal test proves two requests reached the cutting server, and the timeout case is genuinely a timeout in construction — a 2.5 s delayed reply against a 1 s provider timeout, with failure asserted before any answer can count. On GLM T2 I agree with the author: `ledger.finish` returns targets only when `retract_requested` was set while a send was in flight (`retract.rs:193`), whereas here the send returns first, marks the target reached, and the later `provider.retract` call is what makes `ledger.retract` hand the target over (`retract.rs:220`), so removing the call really would leave the server at one request. The engine test is a faithful stand-in for the sinks it claims: production installs the same `LoggingLayer` over a `Logging` whose sink is stderr (`logging/layer.rs:76` and lines 88–94), the Web UI child’s stderr is redirected to `logs/web_ui.log` by the spawner (`service/spawn.rs:329`), ERROR/WARN pass the default WARNING threshold and are not duplicates of each other, so neither level nor dedup can silently drop them, and `engine.recent_logs` reads the same ring the recent-logs route serves. I found no shared-global or fake-server-order hazard: captures and engines are per-test, the fake server records a request before replying, and the push and withdrawal are awaited in sequence; a timeout inversion would need a stall larger than the 1.5 s margin.

**Q3, the docs.** The changed lines are true and the language pairs agree. `docs/release-checklist.md:68`, `docs/release-recovery.md:19`, and `docs/release-recovery.zh-CN.md:19` all now condition the silent fallback to 1.9.2 on Python 3.11 or newer and say an older Python errors and installs nothing, consistent with the wheel probe reported in the brief, which I could not rerun. In section 26, `docs/troubleshooting.md:443` and `docs/troubleshooting.zh-CN.md:419` both say the build starts `rustc` by name except for the program named by `RUSTC`, which is exactly what `xtask/src/ui.rs:382` does with `std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into())`.

**Q4, anything else.** I read all seven files in the reported diff stat — the provider change, the five-test file, and the five documentation files — and found nothing else wrong, unclear, or risky in this commit beyond F1 and F2, both confined to test comments and assertions; no product-code problem was found.

## 4. Verdict

**Yes**, I would sign off `a9967801`, on the conditions that F1 and F2 are either corrected or explicitly accepted as non-blocking P3 follow-ups; if the helper is strengthened, the author’s usual test run should be repeated. No product-code change is required.

## 5. Not reviewed

- I ran no program, test, mutation, or installer probe; run outcomes, including the mutation proof and the uv/pip probe, are taken from the brief.
- The Python oracle at `/private/tmp/aiia-oracle` was not read; no question in this part required an oracle comparison.
- `docs/rust-rewrite/audit.md` and `docs/rust-rewrite/decisions.tsv` were not re-audited, and nothing before `af988028` was reviewed, per the brief.
- Reqwest internals beyond `error.rs` and the URL-attachment sites in its client/response code were not read, nor were hyper’s own error texts.
- The release and troubleshooting documents were read at the changed lines and their immediate context, not in full; `CHANGELOG.md` was read only at its head for the T4 answer.
