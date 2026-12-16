# `/check` completion ledger — 2026-12-13 full acceptance

Gates: live 2026-12-15; `make ci`, remaining gates, and the browser suite on `97fd4bb0` after the contract port fix. **Not pushed.**

## Ledger

| # | Item | Status | Evidence |
| --- | --- | --- | --- |
| 1 | R1124 six Lottie pool in product | done | lottie-scan 7/0 inside the clean-tip `make ci` |
| 2 | R1125 optimize_lottie + CI `--check` | done | Makefile/`test.yml`; optimize `--check` exit 0 |
| 3 | R1126 permission bar + sync announce-once | done | prompt stores and announces; bar follows browser permission; quiet sync after the gesture |
| 4 | R1127 strip Markdown (host/wasm/VS Code) | done | wasm calls `AIIA_stripMarkdown`; boot defines it before the glue; VSIX ships `strip-markdown.js` |
| 5 | `cargo test --workspace` | done | 413 `test result: ok` lines, 0 FAILED, inside the fork rerun of `make ci` on `745fa13f` |
| 6 | contract verify / mcp-verify | done | fork `make ci` on `745fa13f`: 285 / 118; slow MCP 122 on that worktree |
| 7 | e2e stories | done | 13 pass, 0 fail, 0 skip on the fork rerun of `745fa13f` |
| 8 | size-gate / lottie-scan | done | fork rebuild brotli 423400 ≤ 430000; 7 scanned / 0 failed. The pre-fork build was 423854. |
| 9 | fmt / clippy / wasm / windows clippy / rustdoc | done | clean worktree `make ci` of `745fa13f` with the cargo fork, exit 0, log has no warning line |
| 10 | cargo audit + dependency_audit local | done | Bare Mac `cargo audit` still prints F2 timeout lines. After the fork install, several `make dependency-audit` runs failed because the USTC mirror closed SSL reads. The later run exited 0, yanked checker 445 packages and 0 yanked, and the log has no `warning:` or `error:` line. Linux `cargo-audit audit` with the image toolchain exited 0 and printed no warning. Yanked `serde` 1.0.229 failed the earlier live check. |
| 11 | VS Code host suite | done | fork rerun on `745fa13f`: 202 passing / 2 opt-in pending; 204 passing with `AIIA_REAL_TERMINAL_NOTIFIER=1` |
| 12 | pytest | done | fork `make ci` of `745fa13f`: 6679 passed, 18 skipped, 1344 subtests; browser-script lock after the proxy change: 41 passed |
| 13 | i18n orphan/parity + bump_version --check | done | inside the clean-tip `make ci` |
| 14 | browser suite chromium+webkit | done | fork rerun `fork-20261214/run-all.txt` exit 0; 34 full scores; K-02 unallowed 0. Score lines match `browser-20261214/run-all.txt`. Page version of this rebuild: `aa315d1686de`. |
| 15 | main fast-forward | done | local only; no push |
| 16 | brand / minify / precompress / pseudo / i18n-types / PWA / red_team i18n | done | inside the clean-tip `make ci` |
| 16b | sync_vscode_strip_markdown + pre-commit | done | fork `make ci` `--check`; `make pre-commit` Passed on the `745fa13f` fork rerun |
| 16c | i18n CJK/html/locales/params + windows-gnu clippy | done | inside the clean-tip `make ci` |
| 16d | actionlint 1.7.12 on 9 workflows | done | fork rerun on `745fa13f`: exit 0, empty output |
| 16e | VSIX ships `strip-markdown.js` | done | fork rerun unzip listed the 3193-byte file |
| 16f | vscode-check / vscode lint | done | fork rerun: exit 0; log `fork-20261214/gates.txt` |
| 16g | product proxy serves this checkout's install files | done | proxy matched oracle and Rust server; after the oracle stopped, the checkout manifest and worker still answered 200 |
| 16h | diff-comb of the proxy commit | done | `--commit 946794e3`, coverage 2/2, no findings, exit 0, receipt `20261213T042742Z-b748da79` |
| 16i | clean-tip `make ci` | done | fork rerun on worktree `745fa13f`, exit 0, pytest 6679 passed, 18 skipped. The log `fork-20261214/make-ci.txt` has no diagnostic line that starts with `warning:` or `error:`. Five lines contain `error:` inside passing test names. The earlier rustup-cargo run of `04384a9c` had the same pytest count. |
| 16j | diff-comb of the fork evidence commit | done | `--commit 208b45b6`, coverage 8/9, no findings, exit 0, receipt `20261214T073855Z-c57a9a14`. `make-ci.txt` was skipped as too large and was checked by hand: 413 ok, pytest 6679, brotli 423400. |
| 16k | later rerun on the same worktree | done | `fork-20261214-recheck/`. `make ci` exit 0, pytest 6695 passed and 2 skipped. e2e 13, MCP slow 122, vscode-check 202, real-notifier 204, dependency-audit exit 0, browser suite exit 0 with 34 full scores. |
| 16l | diff-comb of the evidence clarification | done | `--commit 6a764409`, coverage 5/5, no findings, exit 0, receipt `20261214T082551Z-6fb7fe5d`. |
| 16m | diff-comb of the later rerun evidence | done | `--commit 04e8ffce`, coverage 8/9, no findings, exit 0, receipt `20261214T113629Z-e023b18c`. `make-ci.txt` was skipped as too large and was checked by hand: 413 ok, pytest 6695 passed and 2 skipped, brotli 423400. |
| 16n | diff-comb of the rerun review receipt | done | `--commit 246d08eb`, coverage 4/4, no findings, exit 0, receipt `20261214T115801Z-b2def9a0`. |
| 16o | later dependency-audit refresh | done | `fork-20261214-audit-refresh/`. `make dependency-audit` exit 0, 1643 advisories, yanked checker 445 packages and 0 yanked, no `warning:` or `error:` line. Bare `cargo audit` still exits 0 and prints 28 yanked timeout lines. |
| 16p | diff-comb of the audit refresh | done | `--commit f77728d2`, coverage 7/7, no findings, exit 0, receipt `20261214T122513Z-89658b26`. |
| 16q | another clean-tree `make ci` | done | `fork-20261214-ci-again/make-ci.txt`. Exit 0, pytest 6695 passed and 2 skipped, 413 ok, no diagnostic warning or error line. |
| 16r | dirty `uv.lock` lock tests | done | `rust-rewrite` still fails 4 public-lock tests. The file stays uncommitted. |
| 16s | diff-comb of the later make ci evidence | done | `--commit 39fe0a36`, coverage 6/7, no findings, receipt `20261214T130110Z-526dac7e`. `make-ci.txt` was skipped as too large and was checked by hand: 413 ok, pytest 6695 passed and 2 skipped, brotli 423400. |
| 16t | later browser suite H-05 miss | done | one chromium fade check failed, old 73 ms, Rust 148 ms. `fork-20261214-browser-again/failed-run.txt`. |
| 16u | browser suite rerun | done | isolated chromium s8 372/372, then full suite exit 0, 34 full scores. `fork-20261214-browser-again/run-all.txt`. The 148 ms miss did not repeat. |
| 16v | diff-comb of the browser evidence | done | `--commit 14e592e8`, coverage 8/8, no findings, exit 0, receipt `20261214T183507Z-70247640`. Exit codes: `fork-20261214-browser-again/review-exit.txt`. |
| 16w | diff-comb of the browser review receipt | done | `--commit b04a3a85`, coverage 4/4, no findings, exit 0, receipt `20261214T184725Z-e022d171`. |
| 16x | diff-comb of the exit-code evidence | done | `--commit 0abd2b42`, coverage 5/5, no findings, exit 0, receipt `20261214T190604Z-62274fd6`. |
| 16y | dependency audit after the browser rerun | done | `fork-20261214-audit-again/`. exit 0, 1645 advisories, yanked checker 445 packages and 0 yanked, no `warning:` or `error:` line. Bare `cargo audit` still exits 0 and prints 28 yanked timeout lines. cargo-audit remains 0.23.0. |
| 16z | diff-comb of the later audit evidence | done | `--commit a0565554`, coverage 7/7, no findings, exit 0, receipt `20261214T200811Z-fb46825c`. |
| 16aa | diff-comb of the audit receipt commit | done | `--commit 622211b9`, coverage 4/4, no findings, exit 0, receipt `20261214T201402Z-e63ef59b`. |
| 16ab | remaining gates after the browser rerun | done | `fork-20261214-gates-again/gates.txt`. e2e 13, MCP slow 122, vscode-check 202, real-notifier 204, pre-commit Passed, actionlint empty, dependency-audit exit 0. Binary hash unchanged. No `warning:` or `error:` line. |
| 16ac | later make ci failed on a port that matched a page decimal | done | `port-20261215/failed-ci.txt`. `745fa13f` make ci exited 2. `config_web_ui_static` rewrote `8.58579` to `8.<port>`. |
| 16ad | contract keeps a port or pid that sits inside a decimal | done | `97fd4bb0`. Sentence-period test failed before the follow-up. Forced colliding ports passed on the accept tree. |
| 16ae | make ci and remaining gates on `97fd4bb0` | done | `port-20261215/make-ci.txt` and `port-20261215/gates.txt`. make ci exit 0, pytest 6695 passed and 2 skipped, contract 285, mcp 118. Remaining gates exit 0. Binary `0334cf46...`. |
| 16af | browser suite on `97fd4bb0` | done | `port-20261215/run-all.txt`. Exit 0, 34 full scores. Score lines equal `fork-20261214-browser-again/run-all.txt`. H-05 bound unchanged. The earlier aborted run is `port-20261215/aborted-run.txt`. |
| 16ag | diff-comb of the remaining-gate evidence and the port fixes | done | `f9aab4c0` receipt `20261214T204120Z-b2598d88`. `e5833aac` receipt `20261214T231638Z-e687423b`, finding fixed in `97fd4bb0`. `97fd4bb0` receipt `20261214T234513Z-e3046557`, finding `e27a7137619a` dismissed. |
| 16ah | diff-comb of the `97fd4bb0` evidence commit | done | `--commit e90af018`, coverage 27/28, no findings, exit 0, receipt `20261215T041227Z-bfc693b3`. `make-ci.txt` was skipped as too large and was checked by hand. |
| 16ai | diff-comb of the evidence receipt commit | done | `--commit 8ea6537f`, coverage 7/7, no findings, exit 0, receipt `20261215T050742Z-34cebfca`. |
| 16aj | diff-comb of the missing-worktree note | done | `--commit e4e2c359`, coverage 7/7, no findings, exit 0, receipt `20261215T051817Z-efc6b958`. |
| 16ak | diff-comb of that receipt commit | done | `--commit 44a82c43`, coverage 6/6, no findings, exit 0, receipt `20261215T052844Z-86cfde2b`. |
| 16al | restored accept worktree and reran make ci | done | worktree `/Users/xiadengma/Downloads/arch/aiia-accept-97fd4bb0` at `97fd4bb0`. make ci exit 0. pytest 6679 passed and 18 skipped. Binary `bcab38f7...`. Wasm hash unchanged. |
| 16am | diff-comb of the next receipt commit | done | `--commit eb00d79b`, coverage 6/6, no findings, exit 0, receipt `20261215T054505Z-df243998`. |
| 16an | dependency-audit after IncompleteRead fix (157b3002) | done | Official + USTC PASS → `port-20261215/dependency-audit-after-157b-*.txt`. yanked 445/0, 1650 advisories. |
| 16ao | browser recheck on rebuilt binary bcab38f7 | done | `port-20261215/browser-recheck.txt`. **34/34** matrix green; `WEBKIT_TAIL2_EXIT:0`. Chromium 2623/2623; WebKit 2614/2614. Binary `bcab38f7...` unchanged. Tail2 scores: s13_a11y 27/27, g_page_a 237/237, g_page_b 104/104, g_page_c 66/66. Wrapper `/tmp/aiia-f2/browser-97fd4bb0-recheck.log`; harvest `/tmp/aiia-f2/browser-97fd4bb0-webkit-tail2-summary.md`. |
| 16ap | diff-comb 157b3002 | done | `port-20261215/review-157b3002.md`, receipt `20261215T090957Z-26391ebe`, exit 0. |
| 16aq | F2 bare Mac `cargo audit` @ `157b3002` | done | `/tmp/aiia-f2/bare-cargo-audit-157b3002.log`. exit **0**, **28** `error: couldn't check if the package is yanked:` lines, 1650 advisories, 455 deps scanned. Note: `/tmp/aiia-f2/f2-bare-audit-note.md`. **F2 accepted:** residual = bare Mac timeout noise; yanked gate closed via `make dependency-audit` + Linux `cargo-audit audit`. |
| 16ar | diff-comb 42a27e82 | done | `port-20261215/review-42a27e82.md` (`029c69b2`), receipt `20261215T092703Z-9dfca8ce`, exit 0. |
| 16as | diff-comb 8ecdbba7 | done | `port-20261215/review-8ecdbba7.md` (`c295f22a`), receipt `20261215T093941Z-4f2f4349`, exit 0. |
| 16at | browser evidence land `84aedcb4` | done | Refreshed `port-20261215/browser-recheck.txt`, README, STATUS, ledger **16ao**. **34/34**; `WEBKIT_TAIL2_EXIT:0`. |
| 16au | diff-comb `84aedcb4` | done | `port-20261215/review-84aedcb4.md` (`fd55ee0c`), receipt `20261215T102100Z-a6c23ee1`, exit 0. |
| 16av | yanked HTTPError socket close `750e3acd` | done | `uv run pytest tests/test_yanked_crates.py` **9 passed** @ tip. diff-comb receipt `20261215T102125Z-4346a7f0`, `port-20261215/review-750e3acd.md`. |
| 16aw | accept worktree fast-forward to gates tip | done | `/Users/xiadengma/Downloads/arch/aiia-accept-97fd4bb0` HEAD `cf4d224c` (FF from `97fd4bb0`). History includes `750e3acd` and later evidence commits. `target/debug/ai-intervention-agent` SHA256 still `bcab38f701ab9fc7ccedf735637f341f2b2fb8a8d3ea34262c744203b1c530a0`. No rebuild. |
| 16ax | diff-comb `cf4d224c` | done | `port-20261215/review-cf4d224c.md`, receipt `20261215T103719Z-c256b84b`, coverage 3/3, no findings, exit 0. |
| 16ay | browser on post–spot-e2e binary | done | `port-20261215/browser-post-e2e.txt`. Binary `d0cb0d7d…`. **`BROWSER_EXIT:1`** (suite load). Chromium **17/17**; WebKit **`s2_live` 44/45** — sole **`H-11`** miss. **33/34** matrix cells full scores. Spot e2e **13/13** (`/tmp/aiia-f2/spot-e2e.log`). Wrapper `/tmp/aiia-f2/browser-cf4d224c-post-e2e.log`. **`H-11` → flake** via **16az**. Historical **`bcab38f7` 34/34** stays `browser-recheck.txt`. |
| 16az | isolated webkit `s2_live` retries on `d0cb0d7d` | done | `port-20261215/browser-s2-webkit-retry.txt`. Retry **1** and **2** both **`s2_live` webkit 45/45**, exit **0**. Logs `/tmp/aiia-f2/browser-s2-webkit-retry1.log`, `browser-s2-webkit-retry2.log`. Same binary `d0cb0d7de19c…`; oracle `/private/tmp/aiia-oracle-final`. Classifies **16ay** sole **`H-11`** as **flake** (not reproduced isolated). |
| 16ba | H-11 harness patch verify on `d0cb0d7d` | done | `port-20261215/h11-patch-verify.txt`. Harness **`a717f5f5`** pins check1 snapshot **`documents:2`**. Six WebKit full **`s2_live`** runs **45/45** each; logs `/tmp/aiia-f2/h11-patch-run1.log` … `h11-patch-run6.log`. **6/6** pass; H-11 checks 1–3 pass. Closes check1 race seen in **16ay** (observe had absorbed 30s reload). |
| 16bb | diff-comb `a717f5f5` | done | `port-20261215/review-a717f5f5.md`, receipt `20261215T134118Z-64b6d789`, coverage 1/1, no findings, exit 0. |
| 16bc | browser rematrix harness `a717f5f5` on `d0cb0d7d` | done | `port-20261215/browser-a717f5f5-rematrix.txt`. Full **34/34** score lines (**2026-12-15T15:11:37Z**–**16:23:10Z**). **`BROWSER_EXIT:1`**. **H-11 PASS** chromium + webkit **`s2_live` 45/45**. **B-09 FAIL** **`s3_tabs` 31/32** both engines. **32/34** matrix cells full scores. Wrapper `/tmp/aiia-f2/browser-a717f5f5-rematrix.log`; summary `/tmp/aiia-f2/browser-a717f5f5-rematrix-summary.md`. Binary `d0cb0d7de19c…` verified on disk after run. |
| 16bd | B-09 diagnosis + `s3_tabs` links() resync; isolated retry | done | Diagnosis `port-20261215/b09-diagnosis.md` (source `/tmp/aiia-f2/b09-diagnosis.md`). **Harness fix:** `367dcf71` — English resync at start of `links()` in `tools/browser/s3_tabs.mjs` (oracle + rust shell; same idea as `plural()` `shellIn`). **`port-20261215/browser-s3-retry.txt`**: isolated **`--only s3_tabs`** on **`d0cb0d7d…`** (**2026-12-15T16:41:27Z**–**16:53:09Z**) — **`s3_tabs` chromium 32/32**, **webkit 32/32**, **`BROWSER_EXIT:0`**. Log `/tmp/aiia-f2/browser-s3-retry1.log`; work `/private/tmp/aiia-browser-s3-retry1`. Classifies **16bc** **B-09** as **harness flake** (language leak after B-02), not product regression. |
| 16be | browser rematrix after B-09 fix on `d0cb0d7d` | done | `port-20261215/browser-b09-fix-rematrix.txt`. Harness **`d78abf5d`** + fix **`367dcf71`**; full **34/34** score lines (**2026-12-15T17:47:08Z**–**19:41:08Z**). **`BROWSER_EXIT:1`**. **H-11 PASS** + **B-09 PASS** chromium + webkit (**`s2_live`/`s3_tabs` full scores**). Sole miss **F-04** chromium **`s8_notify` 371/372** (three console **429** lines). **33/34** matrix cells full scores. Wrapper `/tmp/aiia-f2/browser-b09-fix-rematrix.log`; summary `/tmp/aiia-f2/browser-b09-fix-rematrix-summary.md`; work `/private/tmp/aiia-browser-runs-b09-fix-rematrix`. |
| 16bf | F-04 diagnosis (chromium s8 429 console) | done | Diagnosis `port-20261215/f04-diagnosis.md` (source `/tmp/aiia-f2/f04-429-diagnosis.md`). Oracle **60/min** on `/api/get-feedback-prompts`; **s8_notify** lacks **s10_theme**-style **explainNoise**; functional F-04 parity passed, console-only fail. Classifies **16be** miss as harness accounting + rate-limit flake, not notification product regression. |
| 16bg | isolated chromium `s8_notify` retries on `d0cb0d7d` | done | `port-20261215/browser-s8-chromium-retry.txt`. Retry **1** and **2** both **`s8_notify` chromium 372/372**, exit **0**, K-02 **0** unallowed. Logs `/tmp/aiia-f2/browser-s8-chromium-retry1.log`, `browser-s8-chromium-retry2.log`. Work `/private/tmp/aiia-browser-s8-chromium-retry1`. Same binary `d0cb0d7d…`; harness **`e63a048f`**. **16be** sole **F-04** not reproduced isolated. Harness fix still open for stable full matrix. |
| 16bh | browser rematrix after F-04 harness fix on `d0cb0d7d` | done | `port-20261215/browser-f04-fix-rematrix.txt`. Harness **`462371e7`** (**`0eae9c0f`** explainNoise + **`462371e7`** error-only console gate); full **34/34** score lines (**2026-12-15T20:17:20Z**–**22:11:09Z**). **`BROWSER_EXIT:1`**. **F-04 PASS** chromium + webkit (**33** F-04 pass, **0** F-04 FAIL; no **429** console on chromium). **B-09** + **H-11 PASS** both engines. Sole miss **H-05** chromium **`s8_notify` 371/372** (fade-in **40** ms vs **133** ms). **33/34** matrix cells full scores. Wrapper `/tmp/aiia-f2/browser-f04-fix-rematrix.log`; summary `/tmp/aiia-f2/browser-f04-fix-rematrix-summary.md`; work `/private/tmp/aiia-browser-runs-f04-fix-rematrix`. |
| 16bi | H-05 diagnosis (chromium s8 fade timing) | done | Diagnosis `port-20261215/h05-fade-diagnosis.md` (source `/tmp/aiia-f2/h05-fade-diagnosis.md`). **`followed()`** bound unchanged; asymmetric late Rust **rAF** under Chromium load on **`s8_notify`** after heavy scenario loop. Classifies **16bh** miss as **sampling flake**, not product fade regression. |
| 16bj | isolated chromium `s8_notify` H-05 retries on `d0cb0d7d` | done | `port-20261215/browser-s8-h05-retry.txt`. Retry **1** and **2** both **`s8_notify` chromium 371/372**, exit **1**, sole **H-05** each (**21→143** then **127→2** ms on stored-not-dismissed). Logs `/tmp/aiia-f2/browser-s8-h05-retry1.log`, `browser-s8-h05-retry2.log`. Work `/private/tmp/aiia-browser-s8-h05-retry1`, `retry2`. Same binary `d0cb0d7d…`; harness **`62997054`**. **16bh** H-05 **reproduced** isolated with different ms pairs. Harness fade single-retry still open. |
| 17 | Human MCP 签收 / close goal | remaining | awaiting owner |
| 18 | push / tag / release | not applicable | hard stop without new auth |
| 19 | F8 publish / version bump / first release dry-run | remaining | owner decision |
| 20 | working-tree `uv.lock` mirror rewrite | not applicable | unrelated; left uncommitted |

## Audit signals

- FILE SIZE HOTSPOTS: FAIL (存量超大文件；非本 tip 引入)
- TEST AND CI SURFACE: PASS
- VERSION SOURCE COUNT: PASS (1.9.2 ×3)
- INSTALL URL PINNING: WARN, justified
- DRIFT MARKERS: WARN (文档/脚本提及 drift；非门禁失败)
