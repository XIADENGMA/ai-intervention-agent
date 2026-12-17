Contract port collision, then the gates on 97fd4bb0.

Goal: finish /goal /check 完整验收项目 on the current tip.
The live gates ran on the detached worktree /Users/xiadengma/Downloads/arch/aiia-accept-745fa13f while that directory existed.
That worktree was at 97fd4bb0 and stayed clean through the gates.
The directory is now missing. git still lists it as prunable.
Local main is 97fd4bb0 plus the evidence commits. Not pushed.
The main checkout binary is not the acceptance binary. Its hash is not the hash recorded below.

failed-ci.txt
    make ci on 745fa13f exited 2.
    Contract was 284 pass and 1 fail. The failed scenario is config_web_ui_static.
    The index body keeps 8.58579 in the golden. The normalized run wrote 8.<port>.
    The word boundary treats the dot as a boundary, so a server port equal to those digits rewrote the page.

forced-59554-before.txt
    config_web_ui_static failed. The golden keeps 3.59554. The run shows 3.<port>.
    That rewrite shows the server port digits were 59554.
    forced-before-commands.txt records the temporary override command.
    The override is not in the current tree. claim_port has no AIIA_CONTRACT_PORT.

forced-50001-before.txt
    The same scenario passed. This log does not print the port.
    The later accept-tree log names PORT 50001 and passes.

The fix
    replace_whole_number keeps a match when a digit sits on the far side of a neighboring dot.
    A sentence period does not keep the digits.
    HTTP ports and MCP ports and pids use that helper.
    decimal-test-before.txt shows the two decimal tests failed before e5833aac.
    period-test-before.txt shows the sentence-period test failed before 97fd4bb0.
    Fixes: e5833aac and 97fd4bb0.
    contract-lib-after-fix.txt: 110 passed.
    contract-lib-after-period.txt: 111 passed.
    clippy.txt: cargo clippy -p aiia-contract --all-targets -- -D warnings on 97fd4bb0, CLIPPY_EXIT:0.

period-test-before.txt
    The sentence-period test failed on the first helper.
    The body stayed listening on 59554. version 59554.25.

forced-after-fix.txt
    On the accept tree, forced ports 58579, 59554, 61337, and 50001 all passed config_web_ui_static.
    forced-main-no-wasm.txt is the same forced run on the main checkout. It failed because that tree had no wasm page. The log says GET / answers 503 without one.
    The accept tree is the live contract surface.

mcp-slow.txt
    After the first fix, MCP slow passed 122/122. Exit 0.

make-ci-e5833aac.txt
    make ci on e5833aac exited 0. pytest 6695 passed, 2 skipped. Contract 285. MCP 118. brotli 423400.

make-ci.txt
    make ci on 97fd4bb0 started 2026-12-14T23:39:28Z and ended 2026-12-14T23:52:06Z.
    Exit 0. Contract 285. MCP 118. pytest 6695 passed, 2 skipped, 1344 subtests.
    Workspace tests: 413 test result ok lines, 0 FAILED.
    size-gate brotli 423400. Page version aa315d1686de.
    app_bg.wasm 1299042 bytes, brotli 404939.
    No line starts with warning: or error:.
    Five lines contain error: inside passing test names.
    Binary before: 5eb3866f8a9a0576f92b0136a8f718a7e599f29ec92ca8359a1b97df0af28936.
    Binary after: 0334cf46333cb3fd2fd9ae0c9a7c136f1efe05700d6ce53013990261d04bc4b2.

gates.txt
    Remaining gates on 97fd4bb0 started 2026-12-15T00:01:44Z and ended 2026-12-15T00:08:24Z.
    All exit 0. pre-commit Passed. e2e 13/13. MCP slow 122/122.
    npm ci found 0 vulnerabilities. vscode-check 202 passing, 2 pending.
    vscode lint exit 0. real notifier 204 passing. actionlint exit 0.
    dependency-audit exit 0. 1645 advisories. yanked checker 445 packages, 0 yanked.
    VSIX BUILD_ID 97fd4bb0. vsix-strip.txt lists extension/strip-markdown.js at 3193 bytes.
    Binary hash before and after stayed 0334cf46333cb3fd2fd9ae0c9a7c136f1efe05700d6ce53013990261d04bc4b2.
    Wasm hash 39d08a2524a4242f34802ca46ae563fb32170f89bf2d6e6cac2e27938bbbac93.
    No diagnostic warning or error line.

aborted-run.txt
    The first browser run on 97fd4bb0 started 2026-12-15T00:15:35Z.
    The wrapper scores stopped at s3_tabs chromium 32/32.
    The wrapper log does not print an abort line.

aborted-s4.txt
    The chromium s4_submit log from that work dir has three FAIL lines.
    Two name a closed browser or context. One says fetch failed.
    Those failures are the host stop. They are not a product failure.

run-all.txt
    Full suite rerun started 2026-12-15T01:20:08Z and ended 2026-12-15T03:12:09Z.
    Exit 0. Load at start was 5.49.
    Binary dated Dec 15 07:49:18. HEAD 97fd4bb0.
    Binary 0334cf46333cb3fd2fd9ae0c9a7c136f1efe05700d6ce53013990261d04bc4b2.
    Wasm 39d08a2524a4242f34802ca46ae563fb32170f89bf2d6e6cac2e27938bbbac93.
    34 score rows, each full, no skip.
    The score lines equal fork-20261214-browser-again/run-all.txt.
    Every K-02 line that opened a Rust page reports 0 unallowed errors, warnings, and page errors.
    Both s12 rows say no Rust page was opened through openPage.
    The 34 detail logs have no failed check. The text FAIL appears only inside ERR_FAILED on allowed lines.
    h05-bound.txt copies the fade check from tools/browser/s8_notify.mjs.
    The bound is delay >= 0 and delay < 400, and delay < 120 or delay <= other + 50.
    Both sides must pass. The worktree stayed clean. The binary hash did not change.

h05-fade.txt
    Chromium fade: nothing stored old 24 ms Rust 37 ms; stored entry old 14 ms Rust 43 ms; non-JSON old 2 ms Rust 35 ms.
    WebKit fade: nothing stored old 11 ms Rust 6 ms; stored entry old 7 ms Rust 5 ms; non-JSON old 10 ms Rust 13 ms.

Reviews
    diff-comb --commit f9aab4c0: coverage 6/6, no findings, exit 0, receipt 20261214T204120Z-b2598d88.
    diff-comb --commit e5833aac: coverage 2/2, exit 0, receipt 20261214T231638Z-e687423b.
    Finding 649cfac5191d, medium: a trailing period stopped replacement. The failing sentence-period test confirmed it. Fixed in 97fd4bb0.
    diff-comb --commit 97fd4bb0: coverage 1/1, exit 0, receipt 20261214T234513Z-e3046557.
    Finding e27a7137619a, medium: leading-dot decimals such as .59554 are masked.
    Dismissed. The original word-boundary rule already replaced .59554. The current helper matches that replacement and keeps 3.59554. The page golden has no leading-dot five-digit fraction.

F2 stays open. A bare cargo audit still prints yanked timeout lines.
The dirty uv.lock stays uncommitted.
diff-comb `--commit e90af018`: coverage 27/28, no findings, exit 0, receipt `20261215T041227Z-bfc693b3`.
`make-ci.txt` was skipped as too large. `make-ci-hand-check.txt` records the hand check.

diff-comb `--commit 8ea6537f`: coverage 7/7, no findings, exit 0, receipt `20261215T050742Z-34cebfca`.
diff-comb `--commit e4e2c359`: coverage 7/7, no findings, exit 0, receipt `20261215T051817Z-efc6b958`.
diff-comb `--commit 44a82c43`: coverage 6/6, no findings, exit 0, receipt `20261215T052844Z-86cfde2b`.
diff-comb `--commit eb00d79b`: coverage 6/6, no findings, exit 0, receipt `20261215T054505Z-df243998`.

A later check found the old accept worktree directory missing. A new detached worktree was added at /Users/xiadengma/Downloads/arch/aiia-accept-97fd4bb0 on 97fd4bb0.
make ci on that tree exited 0. pytest 6679 passed, 18 skipped. That skip count matches the earlier clean fork run before root node_modules existed.
Binary after the rebuild: bcab38f701ab9fc7ccedf735637f341f2b2fb8a8d3ea34262c744203b1c530a0.
Wasm hash stayed 39d08a2524a4242f34802ca46ae563fb32170f89bf2d6e6cac2e27938bbbac93.
Log: /tmp/aiia-f2/make-ci-97fd4bb0-recheck.log.
crates.io still lists cargo-audit 0.23.0 as the newest version.

Accept worktree fast-forward to gates tip
    /Users/xiadengma/Downloads/arch/aiia-accept-97fd4bb0 fast-forwarded from 97fd4bb0 to cf4d224c (docs-only tip; no rebuild).
    Accept HEAD now includes 750e3acd and the evidence commits after it through cf4d224c.
    Binary on disk unchanged: bcab38f701ab9fc7ccedf735637f341f2b2fb8a8d3ea34262c744203b1c530a0 (prefix bcab38f7).
    Ledger row 16aw.

Post-spot-e2e binary and browser (ledger 16ay — recorded)
    Spot cargo xtask e2e on accept tip @ cf4d224c (spot-e2e.log): 13/13, EXIT 0.
    e2e rebuilt target/debug/ai-intervention-agent from bcab38f7... to d0cb0d7de19c257cb32929d3ba0a8319a81b017b93b3a47b48434e2c4998e60a.
    Full browser wrapper /tmp/aiia-f2/browser-cf4d224c-post-e2e.log; work /private/tmp/aiia-browser-runs-cf4d224c-post-e2e.
    Suite finished 2026-12-15T12:32:43Z with BROWSER_EXIT:1. Evidence browser-post-e2e.txt.
    Chromium 17/17 green. WebKit s2_live 44/45 — sole miss [webkit] H-11 in sign-in (old page documents 3 vs 2). All other 33 matrix cells full scores.
    Prior 34/34 on bcab38f7 remains browser-recheck.txt (historical green unchanged).

Isolated WebKit s2_live retries on d0cb0d7d (ledger 16az)
    After 16ay, two isolated s2_live webkit runs on the same post-e2e binary d0cb0d7de19c257cb32929d3ba0a8319a81b017b93b3a47b48434e2c4998e60a.
    Retry 1: /tmp/aiia-f2/browser-s2-webkit-retry1.log — s2_live webkit 45/45, BROWSER_EXIT:0, 2026-12-15T13:00:20Z–13:05:34Z.
    Retry 2: /tmp/aiia-f2/browser-s2-webkit-retry2.log — s2_live webkit 45/45, S2_WEBKIT_RETRY2_EXIT:0, 2026-12-15T13:01:01Z–13:06:16Z.
    Evidence browser-s2-webkit-retry.txt. Post-e2e H-11 classified flake (sole 16ay miss not reproduced).

H-11 harness patch and verify (ledger 16ba / 16bb)
    Harness commit a717f5f5 on main: s2_live sign-in observe snapshot pins documents:2 for check1.
    diff-comb receipt 20261215T134118Z-64b6d789, coverage 1/1, no findings. review-a717f5f5.md.
    Six WebKit full s2_live runs on binary d0cb0d7de19c257cb32929d3ba0a8319a81b017b93b3a47b48434e2c4998e60a.
    Logs /tmp/aiia-f2/h11-patch-run1.log through h11-patch-run6.log — each 45/45, H-11 checks 1–3 pass.
    Evidence h11-patch-verify.txt. 6/6 PASS; closes 16ay check1 race (observe had absorbed 30s reload).

Browser rematrix on harness a717f5f5 (ledger 16bc)
    Full run-all on binary d0cb0d7de19c257cb32929d3ba0a8319a81b017b93b3a47b48434e2c4998e60a with harness tip a717f5f5.
    Wrapper /tmp/aiia-f2/browser-a717f5f5-rematrix.log; work /private/tmp/aiia-browser-runs-a717f5f5-rematrix.
    2026-12-15T15:11:37Z–16:23:10Z, BROWSER_EXIT:1. Evidence browser-a717f5f5-rematrix.txt.
    H-11 PASS both engines (s2_live 45/45). B-09 FAIL s3_tabs 31/32 chromium and webkit. 32/34 matrix cells green.

B-09 diagnosis and isolated s3_tabs retry (ledger 16bd)
    Diagnosis b09-diagnosis.md (archived from /tmp/aiia-f2/b09-diagnosis.md): harness language drift after B-02; not a717f5f5 product regression.
    Harness fix: commit 367dcf71 — English resync at start of links() in tools/browser/s3_tabs.mjs (oracle.render + renderCurrentPage + shells.set).
    Isolated --only s3_tabs on d0cb0d7d: /tmp/aiia-f2/browser-s3-retry1.log — chromium 32/32, webkit 32/32, BROWSER_EXIT:0, 2026-12-15T16:41:27Z–16:53:09Z.
    Evidence browser-s3-retry.txt. 16bc B-09 classified harness flake.

Browser rematrix after B-09 fix (ledger 16be)
    Full run-all on binary d0cb0d7d with harness d78abf5d (367dcf71 links resync on main).
    Wrapper /tmp/aiia-f2/browser-b09-fix-rematrix.log; work /private/tmp/aiia-browser-runs-b09-fix-rematrix.
    2026-12-15T17:47:08Z–19:41:08Z, BROWSER_EXIT:1. Evidence browser-b09-fix-rematrix.txt.
    H-11 PASS and B-09 PASS both engines. Sole miss F-04 chromium s8_notify 371/372 (429 console lines). 33/34 matrix cells green.

F-04 diagnosis (ledger 16bf)
    Diagnosis f04-diagnosis.md (archived from /tmp/aiia-f2/f04-429-diagnosis.md).
    Oracle 60/min on /api/get-feedback-prompts; s8_notify missing s10_theme-style explainNoise.
    Functional F-04 parity passed on rematrix; failure is console-only on Chromium.

Isolated chromium s8_notify retries on d0cb0d7d (ledger 16bg)
    After 16be, two isolated s8_notify chromium runs on the same post-e2e binary d0cb0d7de19c257cb32929d3ba0a8319a81b017b93b3a47b48434e2c4998e60a.
    Retry 1: /tmp/aiia-f2/browser-s8-chromium-retry1.log — s8_notify chromium 372/372, BROWSER_EXIT:0, 2026-12-15T19:54:40Z–20:00:50Z.
    Retry 2: /tmp/aiia-f2/browser-s8-chromium-retry2.log — s8_notify chromium 372/372, S8_CHROMIUM_RETRY2_EXIT:0.
    Evidence browser-s8-chromium-retry.txt. 16be F-04 classified flake (sole miss not reproduced); harness explainNoise fix still tracks for stable 34/34.

Browser rematrix after F-04 harness fix (ledger 16bh)
    Full run-all on binary d0cb0d7d with harness 462371e7 (0eae9c0f explainNoise + 462371e7 per-scenario error-only console gate).
    Wrapper /tmp/aiia-f2/browser-f04-fix-rematrix.log; work /private/tmp/aiia-browser-runs-f04-fix-rematrix.
    2026-12-15T20:17:20Z–22:11:09Z, BROWSER_EXIT:1. Evidence browser-f04-fix-rematrix.txt; summary /tmp/aiia-f2/browser-f04-fix-rematrix-summary.md.
    F-04 PASS both engines (zero 429 console noise on chromium s8_notify). B-09 and H-11 PASS both engines.
    Sole miss H-05 chromium s8_notify 371/372 (fade-in old 40 ms vs Rust 133 ms on stored-not-dismissed iPhone row). 33/34 matrix cells green.

H-05 diagnosis and isolated s8_notify retries (ledger 16bi / 16bj)
    Diagnosis h05-fade-diagnosis.md (archived from /tmp/aiia-f2/h05-fade-diagnosis.md): Chromium rAF sampling flake under load; followed() bound unchanged.
    Isolated s8_notify chromium on d0cb0d7d after 16bh: /tmp/aiia-f2/browser-s8-h05-retry1.log — 371/372, H-05 21→143 ms, BROWSER_EXIT:1, 2026-12-15T23:36:25Z–23:42:34Z.
    Retry 2: /tmp/aiia-f2/browser-s8-h05-retry2.log — 371/372, H-05 127→2 ms, BROWSER_EXIT:1, 2026-12-15T23:44:38Z–23:50:47Z.
    Evidence browser-s8-h05-retry.txt. 16bh H-05 reproduced isolated; harness fade single-retry landed later as 36b6f3bb.

Isolated chromium s8_notify after H-05 fix (ledger 16bk)
    Harness 36b6f3bb: checkIos before SCENARIOS; one fade re-sample; followed() bound unchanged.
    Iso 1: /tmp/aiia-f2/browser-s8-h05-iso1.log — s8_notify chromium 372/372, H-05 37/0, BROWSER_EXIT:0, 2026-12-16T02:00:44Z–02:06:53Z.
    Iso 2: /tmp/aiia-f2/browser-s8-h05-iso2.log — 372/372, H-05 37/0, BROWSER_EXIT:0, 2026-12-16T02:18:50Z–02:24:58Z.
    Iso 3: /tmp/aiia-f2/browser-s8-h05-iso3.log — 372/372, H-05 37/0, BROWSER_EXIT:0, 2026-12-16T02:24:58Z–02:31:05Z.
    Later this-worker 1: /tmp/aiia-f2/browser-s8-h05-iso-this-worker1.log — 372/372, H-05 37/0, BROWSER_EXIT:0, 2026-12-16T06:04:01Z–06:10:09Z.
    Later this-worker 2: /tmp/aiia-f2/browser-s8-h05-iso-this-worker2.log — 372/372, H-05 37/0, BROWSER_EXIT:0, 2026-12-16T06:18:05Z–06:24:14Z.
    Later this-worker 3: /tmp/aiia-f2/browser-s8-h05-iso-this-worker3.log — 372/372, H-05 37/0, BROWSER_EXIT:0, 2026-12-16T06:24:14Z–06:30:21Z.
    Evidence browser-s8-h05-iso.txt. 16bj H-05 miss not reproduced after the fix.

Browser rematrix2 after H-05 harness fix (ledger 16bl / 16bm)
    Full run-all on binary d0cb0d7d with harness 8506236d (36b6f3bb H-05 fix on main).
    Preferred wrapper /tmp/aiia-f2/browser-h05-fix-rematrix.log aborted after s2_live chromium; no BROWSER_EXIT. Signoff uses rematrix2.
    Completed wrapper /tmp/aiia-f2/browser-h05-fix-rematrix2.log; work /private/tmp/aiia-browser-runs-h05-fix-rematrix2.
    2026-12-16T02:34:18Z–04:26:07Z, BROWSER_EXIT:0. Evidence browser-h05-fix-rematrix.txt.
    34/34 matrix cells full scores. H-05 37/0 both engines (s8_notify 372/372). F-04, B-09, H-11 PASS both engines.
    Chromium 2623/2623. WebKit 2614/2614.
    Chromium g_page_b score 104/104 with K-02 unallowed 1 (ERR_NETWORK_IO_SUSPENDED @ /api/events). Diagnosis k02-gpageb-diagnosis.md (archived from /tmp/aiia-f2/k02-gpageb-diagnosis.md) classifies that miss as a flake. Rematrix4 later recorded chromium g_page_b K-02 unallowed 0. Ledger 16bm done.

diff-comb of H-05 harness fix 36b6f3bb (ledger 16bo)
    review-36b6f3bb.md. Coverage 1/1, no findings, exit 0, receipt 20261216T093933Z-84346cef.

Browser rematrix3 after H-05 harness fix (ledger 16bn)
    Wrapper /tmp/aiia-f2/browser-h05-fix-rematrix3.log START 2026-12-16T06:35:21Z; work /private/tmp/aiia-browser-runs-h05-fix-rematrix3.
    Host-aborted 2026-12-16T08:14:30Z mid webkit s10_theme. Work log 51/55 after Target page, context or browser has been closed.
    Last wrapper score s9_settings webkit 345/345. 27/34 N/N. No BROWSER_EXIT. No END.
    Chromium g_page_b 104/104 with K-02 unallowed 0. Evidence browser-h05-fix-rematrix3.txt.
    Not a complete 34-cell historic-clean rematrix. Ledger 16bn done as the abort record.

Browser rematrix4 after rematrix3 abort (ledger 16bp)
    Full run-all on binary d0cb0d7d with harness tip b54e2a25 (36b6f3bb H-05 fix on main).
    Wrapper /tmp/aiia-f2/browser-h05-fix-rematrix4.log; work /private/tmp/aiia-browser-runs-h05-fix-rematrix4.
    2026-12-16T12:00:41Z–13:50:07Z, BROWSER_EXIT:0. Evidence browser-h05-fix-rematrix4.txt; summary /tmp/aiia-f2/browser-h05-fix-rematrix4-summary.md.
    34/34 matrix cells full scores. H-05 37/0 both engines (s8_notify 372/372). Stored-not-dismissed fade chromium old 11 ms / Rust 1 ms; webkit old 9 ms / Rust 5 ms.
    F-04, B-09, H-11 PASS both engines. Chromium 2623/2623. WebKit 2614/2614.
    K-02 unallowed 0 on every cell, including chromium g_page_b 104/104. Complete historic-clean rematrix after rematrix3 abort.

diff-comb of evidence commit b54e2a25 (ledger 16bq)
    review-b54e2a25.md. Coverage 7/7, no findings, exit 0, receipt 20261216T132951Z-b4001a60. Timeout after findings recorded.

Human MCP 签收 is still required before the goal closes.

Fix 157b3002 (yanked gate IncompleteRead)
    IncompleteRead on a sparse index read was outside the caught transport errors, so make dependency-audit could abort before yanked_crates printed FAIL.
    The fix retries truncated reads up to four times and requeues failed crate names at 8, then 2, then 1 worker.
    Measured PASS on tip 157b3002 atop acceptance 97fd4bb0:
    dependency-audit-after-157b-official.txt — index.crates.io path, EXIT:0, 1650 advisories, yanked 445/0, 2026-12-15T07:25:56Z–07:28:29Z.
    dependency-audit-after-157b-ustc.txt — default cargo home USTC mirror, EXIT:0, same counts, 2026-12-15T07:34:05Z–07:35:53Z.
    Source logs: /tmp/aiia-f2/gates-97fd4bb0-audit-fixed-official.log and gates-97fd4bb0-audit-fixed-ustc.log.
    A bare cargo audit may still print yanked timeout lines (F2 product limit). The local gate path is what make ci uses.

Browser recheck on rebuilt binary (bcab38f7...)
    Wrapper log /tmp/aiia-f2/browser-97fd4bb0-recheck.log.
    Harvest /tmp/aiia-f2/browser-97fd4bb0-webkit-tail2-summary.md.
    Evidence file browser-recheck.txt — MATRIX_GREEN 34/34 after WEBKIT_TAIL2_EXIT:0 (2026-12-15T09:31:35Z).
    Chromium 17/17 (2623/2623). WebKit 17/17 (2614/2614). Binary bcab38f701ab9fc7ccedf735637f341f2b2fb8a8d3ea34262c744203b1c530a0 unchanged.
    Tail2 key scores: s13_a11y webkit 27/27; g_page_a webkit 237/237; g_page_b webkit 104/104; g_page_c webkit 66/66.
    Prior green on 0334cf46... remains port-20261215/run-all.txt as the earlier full-run reference on that binary hash.

Review
    diff-comb --commit 157b3002: coverage 3/3, no findings, exit 0, receipt 20261215T090957Z-26391ebe. review-157b3002.md.
    diff-comb --commit df545673: coverage 3/3, no findings, exit 0, receipt 20261215T172409Z-836aa0e6. review-df545673.md.
    diff-comb --commit 367dcf71 --force: coverage 1/1, no findings, exit 0, receipt 20261215T190904Z-bd408a68. review-367dcf71.md.
    diff-comb --commit e63a048: coverage 5/5, no findings, exit 0, receipt 20261215T210434Z-76231ad9. review-e63a048.md.
    diff-comb --commit be6a3d47: coverage 5/5, 1 low (d7868ae7a33f off-by-one 12th→11th in f04-diagnosis), exit 0, receipt 20261215T212439Z-7e2078ea. review-be6a3d47.md. Working-tree fix applied.
    diff-comb --commit 0eae9c0f: coverage 1/1, no findings, exit 0, receipt 20261215T211203Z-33ff2b23. review-0eae9c0f.md.
    diff-comb --commit 462371e7: coverage 1/1, no findings, exit 0, receipt 20261215T211817Z-479fa83c. review-462371e7.md.
    diff-comb --commit 36b6f3bb: coverage 1/1, no findings, exit 0, receipt 20261216T093933Z-84346cef. review-36b6f3bb.md.
    diff-comb --commit HEAD at b54e2a25: coverage 7/7, no findings, exit 0, receipt 20261216T132951Z-b4001a60. review-b54e2a25.md.
    Docs-only DYLD §26 pointers in docs/workflow.md, docs/workflow.zh-CN.md, tools/browser/README.md.

Independent rematrix4 work-log verify (ledger 16br)
    /tmp/aiia-f2/rematrix4-independent-verify.md. Verdict PASS. Work logs under /private/tmp/aiia-browser-runs-h05-fix-rematrix4 only.
    34/34 cells. H-05 37/0 both engines. F-04 0 FAIL. Check-level FAIL hunt 0.
    Wrapper /tmp/aiia-f2/browser-h05-fix-rematrix4.log BROWSER_EXIT:0 END 2026-12-16T13:50:07Z.
    This verify does not close the goal.

Remaining cheap gates after rematrix4 (ledger 16bs)
    /tmp/aiia-f2/gates-after-rematrix4.md on tip 3e8de805.
    vscode-check 202 passing, 2 pending, BUILD_ID 3e8de805, VSCODE_CHECK_EXIT:0. Log /tmp/aiia-f2/gates-after-rematrix4-vscode-retry.log.
    actionlint 1.7.12 empty output, exit 0. Log /tmp/aiia-f2/gates-after-rematrix4-actionlint-tip.log.
    Clean detached worktree pre-commit Passed, PRECOMMIT_CLEAN_TIP_EXIT:0. Dirty main uv.lock still fails check-uv-lock-is-public.
    MCP slow 122 pass, 0 pending, 0 fail, MCP_SLOW_EXIT:0 on rematrix binary d0cb0d7d.... Binary hash unchanged. Log /tmp/aiia-f2/gates-after-rematrix4-mcp-slow.log.
    Real-notifier host run was not repeated. e2e last 13/13 on cf4d224c was not re-run.
    make ci remains open / stale. Last full green is accept 97fd4bb0 / bcab38f7.... No make ci log exists for cf4d224c, b54e2a25, or 3e8de805. Ledger 16bw remaining.

npm semver hold and tip dependency-audit (ledger 16bt / 16bu)
    Commit 97441dbb holds npm semver at 7.8.6 so the audit clears GHSA-rfgr-cjwv-66j6.
    Parent re-ran make dependency-audit on 3e8de805. Log /tmp/aiia-f2/gates-tip-audit-after-semver.log:
    npm audit has no unaccepted findings. cargo audit --no-yanked loaded 1651 advisories and scanned 455 crate dependencies.
    yanked-crates PASS: 445 crates.io packages, 0 yanked. The captured log has no explicit EXIT: line.
    Independent slice /tmp/aiia-f2/pytest-yanked-override-3e8de805.log: pytest 14 passed with ResourceWarning not ignored and none printed; pytest_exit=0.
    npm audit --audit-level=moderate exit 0, finding_count 0. yanked_crates.py PASS 445/0, yanked_crates_exit=0. Lock semver 7.8.6.
    F2 bare Mac timeout noise is unchanged.

diff-comb of 2adaa07f (ledger 16bv)
    review-2adaa07f.md is the neighbor-format archive of DC review --commit 2adaa07f.
    Coverage 4/5, 1 minified skip of CHECK-LEDGER.md, no findings, exit 0, receipt 20261216T100503Z-193f26ea.
    The file is still untracked on main. Parent commit is still required.

Human MCP 签收 is still required before the goal closes. F8 publish remains an owner decision.
