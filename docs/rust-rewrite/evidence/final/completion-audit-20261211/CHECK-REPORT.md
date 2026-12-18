# `/check` report — 2026-12-17 acceptance of the Rust rewrite and the release of 2.0.0

status: 2.0.0 is released and every published file was checked against what was tested; the Dependabot pull requests #150 to #156 are merged as one tested commit and #157 (tracing) as a second one (no 2.0.1: nothing in them fixes a defect of 2.0.0); the human 签收 is pending  
files changed: the 2.0.0 evidence under `release-20261217/`, the ledger, STATUS.md and this report; the code of the day is listed in `release-20261217/tag-commit.txt` (the tag `v2.0.0` is on `8fbf5c8b`)  
scope: on target (`/goal /poteto-mode 验收 rust-write、处理 dependabot 的全部事务， 完成前面任务确定完成后发布新版本2.0.0`)  
user-visible delta: version 2.0.0, one native program per platform in place of the Python package, the Web UI as a WebAssembly page (CHANGELOG.md, `## [2.0.0]`)  
review depth: deep (every gate of the repository on the tag commit, the browser suite, the connection checks of the VS Code extension, three release-workflow runs, the binary of a wheel with the page that CI builds)  
risk tier: release surfaces (PyPI Trusted Publisher, GitHub Release, Open VSX): three manual runs of release.yml, the tests of the wheel, and the checks of the published files in `release.txt`; human 签收 pending  
hard stops: none. The open code-scanning alerts and the human 签收 are open items (below); the pull requests #150 to #156 are handled by one tested commit (`release-20261217/release-after.txt`) and #157 by another (`release-20261217/tracing-157.txt`)  
sibling sweep: the explanation of the binary hashes was tested twice and corrected (file times are in release binaries; a debug binary changes with random object names); the same CI-page difference was looked for in the shipped wheel, not only in the debug binary; the VS Code panel double load was checked in the page, the host and the harness; every log of the wheel test was searched for warning and error lines  
specialists: none. The rules of this workspace forbid subagents, so every check was run by the main agent with local commands and read from the logs  
verification: `make ci` and the remaining gates on `8fbf5c8b` exit 0 (make-ci-8fbf5c8b.txt, gates-8fbf5c8b.txt); the connection checks three times without a flake; GitHub Tests, CodeQL and Scorecard green on the commit; release workflow run 3 green on the commit; the wheel tests (wheel-tests.txt): contract 285/285, MCP slow 122/122, connection checks (page) 32/32, chromium 17 sections 2,623/2,623 and webkit 4 sections 395/395 on the page that CI builds, K-02 clean; the published files (release.txt, published-wheel-tests.txt, uvx-mcp-smoke.txt): PyPI, GitHub Release and Open VSX agree, the wheel from PyPI passes 285/285, 122/122 and 32/32; the Dependabot candidate `e350cc0d`: make ci and the gates exit 0, dry run 50173120254 green, wheel chain on its binary (wheel-tests-e350cc0d.txt); the update of #157 (`0828fb50`): make ci, e2e and MCP slow exit 0 on the candidate, `make dependency-audit` failed twice on the network of this Mac (named, not counted as a pass) and passed with patient numbers, GitHub's Tests, CodeQL, RustSec Audit and Scorecard green on the commit, Dependabot closed the pull request itself (tracing-157.txt)

Scores. The scorecard in the earlier report below was not recomputed. What this continuation adds to it: the release surfaces that the earlier report called "not published" are published and checked file by file (PyPI, GitHub Release, Open VSX, `uvx`); the upgrade path is checked with the real config of the author (same `--print-config` as 1.9.2); the Dependabot state is 0 open alerts and no open pull request that is not handled.

## Findings of this continuation (the first five were dealt with before the tag, the others after it)

- Two tests read API pages that `c023cdb2` had removed; GitHub's Tests run found it on the first push (`0b85f7eb`).
- The VS Code panel could load `strip-markdown.js` twice and showed its fatal-error screen; the connection checks found it (`f555ccbf`). The checks themselves had been broken since R1127 (the build of the extension lacked the file, `8956c76e`) and had one flake on the order of two answers (`8fbf5c8b`).
- The evidence check failed on a work tree where the program had run (`e00f5249`).
- The wheels carry another page than the one the browser suite served: wasm-opt 133 in CI, 134 on this Mac, two different wasm modules for the same sources. The binary of a wheel was tested with the CI page (wheel-tests.txt). The cause of the other differences in the glue is not proven.
- A debug binary changes with every rebuild on this Mac because its debug map names each object file with a random token (two rebuilds in a row: 284 tokens and the signature differ, no time). A release binary differs between two CI checkouts only in the embedded checkout times, the build identifier and the code signature (1,592 of 22,063,376 bytes, 601 clusters, all explained). The first explanation (file times change the debug binary) rested on an experiment that proves nothing and is withdrawn (`binary-compare.txt`).
- The connection harness warned that a source was newer than the binary when the binary came out of a wheel: a false positive. It now compares a binary with the sources only when it is the file that cargo writes (`debug/` or `release/` of a target folder); three cases are shown in `wheel-tests-e350cc0d.txt`, last section.
- The `upload-sarif` step of the Scorecard workflow pinned a commit under a tag that does not exist (`v3.30.11`). It uses `github/codeql-action` v4.39.7 now, like the CodeQL workflow; all 16 distinct pins of the workflows equal the commit of the tag in their comment (`actions-pins-e350cc0d.txt`).
- The Linux wheel build ran the script that `sh.rustup.rs` serves on the day (Scorecard alert #222). It installs rustup 1.29.4 after a sha256 check now. The first version of the fix failed in both Linux legs of the dry run (`unknown proxy name: 'tmp'`: rustup-init acts by the name it is started with); the second is green in all 13 jobs (`ci-pins-followup.txt`).
- The explanation of the 18 skipped tests of `make ci` was incomplete: 15 need `node_modules`, 1 needs the oracle and 2 never run in this tree; they are named one by one in `skip-check-e350cc0d.txt`. Two earlier tries of that check printed other numbers because of mistakes in the check itself (a folder renamed inside the worktree; oracle variables left set in my shell).
- The Dependabot candidate was tested on the files that users install, not only on a cargo build: the VSIX of the Release with the binary of the PyPI wheel (116 connection checks, DIFF 0), the real-socket mDNS tests (4 of 4, none skipped) and the Web UI on a copy of the author's real `config.toml` (12 routes equal to the Python program 1.9.2 but for two named differences).
- Dependabot opened one more pull request after the seven, #157 (`tracing` 0.1.45, `tracing-subscriber` 0.3.24, `Cargo.lock` only). It was made on main in the same way (`0828fb50`: the same lock update without the one edge of Dependabot's file that the update does not need, plus one changelog line) and tested: `make ci`, e2e and MCP slow exit 0, the page is byte-identical to the one of `e350cc0d` (the page has no tracing), `cargo audit` finds nothing. Dependabot closed #157 by itself 2 min 16 s after the push. No 2.0.1: the update fixes no defect of 2.0.0 (`release-20261217/tracing-157.txt`, `dependabot.txt` part 4).
- `make dependency-audit` did not pass on this Mac for that candidate, and it is reported so: `scripts/yanked_crates.py` got `SSL: UNEXPECTED_EOF_WHILE_READING` from the registry mirror in two runs, for six crates each time and not the same six (the fault that STATUS.md calls F2). The same script with 2 workers and 8 tries per crate passes (459 packages, 0 yanked) and the three new versions are in both indexes, not yanked, with the checksums of the lock file. A third run of the same command on the pushed tip (`ec446945`, 03:15Z) passed (exit 0, 2 min 53 s, `release-20261217/dependency-audit-tip-ec446945.txt`); nothing was changed between the runs, so the flake is real and is not claimed to be gone. The script is not changed; making its last pass more patient is a tooling change that is named in the final question (`release-20261217/dependency-audit-tracing-157.txt`).
- Homebrew moved rustup to 1.29.4 on 2026-12-18 at 09:38 local time, and the links in `~/.cargo/bin` (`rustc`, `cargo-clippy`, `rustfmt`, ...) point to the removed 1.29.3 folder: every command that runs through them fails with `could not execute process rustc -vV`. The checks of that day put the proxies of the installed rustup after `~/.cargo/bin` in PATH and so ran the same toolchain (`rustc` 1.100.1 from `rust-toolchain.toml`); the home folder was not changed. The repair for every other project is one line, in the final question (`release-20261217/tracing-157.txt`, section 5).

## Open items

- Human 签收 (ledger row 17): the owner's. It is asked for at the end of the run.
- 138 open code-scanning alerts (139 when `release-20261217/code-scanning.txt` sorted them; the same 138 numbers at the readings of `dependabot.txt`, parts 3 and 4): 40 for Rust (all in test code or in the fake Bark server of the contract), 42 for Python (36 name files that the Rust rewrite removed; no analysis of Python runs any more), 50 for JavaScript (36 in `packages/vscode/webview-ui.js`, which is in the VSIX; they were not read one by one), 6 from Scorecard (four settings of the repository, a vendored binary, and the two accepted advisories of unmaintained crates; the seventh, for the rustup installer in `packaging/pypi/build_manylinux.sh`, is fixed since the Scorecard run of the follow-up commit, `release-20261217/dependabot.txt`, part 3). None was dismissed.
- Optional follow-up for a later release, not needed for 2.0.0: point the header of `config.toml.default` at `docs/configuration.md` (it changes the binary and the goldens, so it needs a release). Done after the release, in the CI only: the rustup pin of `build_manylinux.sh` and the symlink virtual environment of `smoke_wheel.py` (`release-20261217/ci-pins-followup.txt`).
- Third-party notices in CI logs that no file of this repository causes (npm deprecation warnings in the VSIX step and five SARIF warnings in the Scorecard upload; the pip notice about the root user in the two Linux build containers is gone since the follow-up commit): listed in `release-20261217/README.txt`.

## Earlier report (2026-12-13 to 2026-12-16)

The text below is the report of the earlier continuation, kept as it was. Its scores were not recomputed in this continuation.

# `/check` report — 2026-12-13 full acceptance

status: `make ci`, remaining gates, and the browser suite are green on `97fd4bb0`; the contract no longer rewrites a page decimal whose digits equal the server port; **ahead of origin, not pushed**  
files changed: contract port and pid normalizer, acceptance evidence  
scope: on target (`/goal /check 完整验收项目`)  
user-visible delta: the page itself is unchanged; a contract run whose port equals a page coordinate fraction no longer fails `config_web_ui_static`  
review depth: deep (whole-project acceptance + live gates)  
risk tier: CI/release/install surfaces reviewed by actionlint + live local gates; human 签收 pending  
hard stops: push/tag/release deferred (no auth); F8 owner decision; dirty `uv.lock` left uncommitted  
sibling sweep: strip helper order locked by pytest; permission bar compared only after the shared controls; install-file routes now come from this checkout; the audit note, recovery docs, and scripts README name the same local yanked check  
specialists: security and architecture read of the dirty diff; the earlier high finding that `renderCurrentPage` ignores a custom first task was dismissed after reading the page template; the medium finding that the proxy left `/manifest.webmanifest` on the oracle is fixed in `946794e3`  
verification: earlier fork gates on `745fa13f` are recorded in STATUS.md / later `make ci` on `745fa13f` EXIT 2, `config_web_ui_static` rewrote `8.58579` to `8.<port>` / a later run rewrote `3.59554` to `3.<port>` / a control run before the fix passed / the accept-tree forced ports `58579`, `59554`, `61337`, and `50001` passed / `97fd4bb0` make ci EXIT 0, pytest 6695 passed and 2 skipped, contract 285, mcp 118, brotli 423400, no diagnostic warning line / remaining gates EXIT 0, e2e 13, mcp slow 122, vscode-check 202, real-notifier 204, dependency-audit 1645 advisories and yanked 445/0, binary hash unchanged / browser suite EXIT 0, 34 full scores, score lines equal the previous green suite, H-05 bound unchanged / diff-comb `f9aab4c0` coverage 6/6, no findings, receipt `20261214T204120Z-b2598d88` / diff-comb `e5833aac` coverage 2/2, receipt `20261214T231638Z-e687423b`, sentence-period finding fixed in `97fd4bb0` / diff-comb `97fd4bb0` coverage 1/1, receipt `20261214T234513Z-e3046557`, finding `e27a7137619a` dismissed / diff-comb `e90af018` coverage 27/28, no findings, receipt `20261215T041227Z-bfc693b3` / diff-comb `8ea6537f` coverage 7/7, no findings, receipt `20261215T050742Z-34cebfca` / diff-comb `e4e2c359` coverage 7/7, no findings, receipt `20261215T051817Z-efc6b958` / diff-comb `44a82c43` coverage 6/6, no findings, receipt `20261215T052844Z-86cfde2b` / restored accept worktree at `aiia-accept-97fd4bb0` / make ci EXIT 0 with pytest 6679 passed and 18 skipped / binary rebuild hash `bcab38f7...` / wasm hash unchanged / diff-comb `eb00d79b` coverage 6/6, no findings, receipt `20261215T054505Z-df243998` / crates.io still lists cargo-audit 0.23.0 / bare cargo audit still EXIT 0 with yanked timeout lines  

## Project audit scorecard (audit_signals + live tip gates)

| Axis | Score | One line |
| --- | --- | --- |
| Architecture | 8.5 | Permission bar, CSP strip, VS Code strip, and the product proxy stay on one product path |
| Code Quality | 8.0 | Hotspot files remain (`packages/vscode/webview-ui.js` etc.); new strip-order lock |
| Engineering | 9.0 | Live browser suite, workspace tests, contract, e2e, and host suite green |
| Perf & Risk | 8.0 | size-gate under budget; fail-closed notify path; no push |

**Overall: 8.4 / 10**

### Findings that moved scores

- **INCR** FILE SIZE HOTSPOTS (存量): `packages/vscode/webview-ui.js` 7366 lines etc. — not introduced by this tip
- INSTALL URL PINNING WARN: README uses `main` absolute links — **justified** by the published-page link tests
- DRIFT MARKERS WARN: audit/todo/docs tests mention drift; not a gate failure
- F2 yanked-check timeouts: a bare Mac `cargo audit` still prints timeout lines and exits 0. `make dependency-audit` now checks advisories with `cargo audit --no-yanked` and checks yanked versions with `scripts/yanked_crates.py`. That local gate exited 0, and its log has no `warning:` or `error:` line. The release workflow still runs the full `cargo-audit audit`.
- dirty-tree `make ci` previously failed only on the uncommitted mirror `uv.lock`; the clean worktree of the current tip passed `make ci`, including pytest

### no issues found

Against the live gate surface of this continuation: the port collision is fixed in the contract normalizer. The page goldens were not rerecorded. F2 stays open.

### Top 3 leverage moves (post-acceptance)

1. Owner MCP 签收 → close `/goal`
2. Authorize push when ready
3. F8 publish decision
