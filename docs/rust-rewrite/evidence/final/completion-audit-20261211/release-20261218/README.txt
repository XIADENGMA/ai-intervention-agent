Offline page, history rewrite, default texts: evidence of 2026-12-18
=====================================================================

What this folder shows: the five tasks that the owner gave on the afternoon of 2026-12-18, after the release of 2.0.0, and the
checks of them. Plain text, one file for each topic. The format follows `../release-20261217/`. The files of the 2.0.0 release are
not touched. The work is for the next release (2.0.1 by the owner's rule); the owner has not asked for that release yet.

The tasks
  1  The Co-authored-by lines of Cursor out of the history of main, and cursoragent out of Contributors. Done and pushed.
  2  A commit-msg hook that removes the co-author lines of AI coding agents. Commit ca104fd3.
  3  The temporary worktrees and the rustup links. Done.
  4  The default texts of resubmit_prompt and prompt_suffix are made from the config.toml of the owner (three differences: see ledger row 16cw). Commit e8043a3e.
  5  The offline page plays the Overview animation of the owner's design library. Commit fbc4bfc8.
  Findings of the final check, all fixed:
    a  A contract scenario that depends on the clock: commit 1b95de68.
    b  The hook script had no row in the cutover inventory: commit 10007e51.
    c  The oracle could not start: four READMEs under tools/ (browser, golden, ui-dev, vscode-connect) named the removed folder
       ai-intervention-agent-rust, then the .venv of the main checkout, as the Python of the oracle. Neither can run it. They say how to make
       the .venv of the oracle now. The golden README says which worktree records a changed page; the browser README says that the oracle
       worktree stays as the tag has it. Commit b17d0f36.
    d  The proxy of the browser scripts sent the offline page request to the oracle, so s8 checked the old page (and had passed earlier on a
       copied page): the proxy reads the page from a Rust server now (fbc4bfc8), a changed oracle worktree stops a run (b17d0f36).
    e  The check story-6 of s11_story read the raw field of a form. The new default reply has several lines, a browser writes their breaks as CRLF, and the
       server stores LF. The check compares as the server does now (e8043a3e); the product is unchanged.
    f  Two tests of the proxy helper failed on Linux in the first run of GitHub on the pushed head: the helper made its scratch folder in
       /private/tmp, a path that only macOS has. It uses os.tmpdir() now (44152a01), and a new test fails on the old code on a Mac too.
       ci-linux-failure.txt.

Files
  history-rewrite.txt     Task 1: what was done, the numbers, what a rewrite cannot reach, the log of the push, the check of old
                          against new (every commit: same tree, identity, dates, mapped parents), and GitHub after the push.
  rewrite-push.sh.txt, verify-rewrite.py.txt, strip-cursor-trailer.py.txt
                          The three scripts: the push (lease, rule and workflow off and on), the check, and the one callback of
                          git filter-repo.
  offline-animation.txt   Task 5: the file (source and hashes), the player, the worker, the parity with lottie-web, the checks that
                          were added to the browser scripts, and the results.
  parity.mjs.txt, parity-ae.txt
                          The pixel comparison with lottie-web (59 sampled frames at 640 x 640) and its result: 0 differing pixels.
  mutate.py.txt, mutate_sw.py.txt, mutate-copy.sh.txt, mutation.txt
                          Mutation checks: the player is broken in 28 small ways and the worker in 9; the tests must notice each. mutate-copy.sh.txt makes
                          the scratch copy of the tree in which they ran.
  upgrade_check.mjs.txt, upgrade-check.txt
                          A browser that has the worker of 2.0.0 gets the worker of this tree (Chromium and WebKit).
  make-ci.txt             `make ci` on the work tree before the commits (exit 0, 414 `test result: ok` lines, contract 285/285, mcp 118/118, pytest 6931 passed and
                          2 skipped, brotli 423449 <= 430000; the log has 0 `warning:` or `error:` lines). make-ci.sh.txt is the script that ran it, and
                          filter-log.py.txt is the filter that cut the noise lines (the lines that were dropped are counted in the last line). Two more runs did not
                          finish and are not evidence: I stopped one after seven minutes, because three small edits were still
                          due (the exclusion in the large-file hook, a comment in r995, a doc comment in aiia-contract); the log
                          of the other ends with `Terminated: 15`, a signal that I did not send. The run in this file began
                          after all of them, on the tree that was committed.
  gates.txt               `cargo xtask e2e` and `cargo xtask contract mcp-verify --slow` on the same tree.
  browser-s8.txt, browser-s12.txt
                          The browser scripts s8_notify and s12_pages, Chromium and WebKit, in full. Long lines are cut at 600
                          characters.
  browser-s8-firefox.txt, browser-s12-firefox.txt
                          The same scripts in Firefox: the install and offline sections of s8, and the whole of s12.
  rate-limit-boundary.txt, rate-limit-boundary.sh.txt, contract-failure-first-try.txt
                          A contract scenario that failed when the clock crossed a minute: the failure, the reason, the forced runs
                          of the old and the new scenario at chosen seconds, and the log of the first failing `make ci`.
  inventory-gap.txt, pytest-only.sh.txt
                          A gap in the cutover inventory that the first pytest run on the final tree found: the failure, the fix, the
                          check after the fix. pytest-only.sh.txt is the script that ran the pytest stage of `make ci` alone.
  oracle-python.txt, oracle-venv.sh.txt, run-browser.sh.txt, post-ci2.sh.txt, post-ci3.sh.txt, run-suite.sh.txt, final-all2.sh.txt
                          The browser gates could not start the oracle: the failure, the cause (a `uv sync` had emptied the .venv
                          that the READMEs named), the oracle's own .venv, and the scripts. make-ci-second-try.txt is the log of
                          the run in which that sync ran.
  harness-offline-page.txt
                          s8 failed on the plain worktree of the tag: the failing checks, the cause (the proxy), the fix, the tests and what the whole suite said.
  browser-suite.txt       The whole browser suite (every script of tools/browser, Chromium and WebKit) on the final tree, with the K-02 line of each script.
  browser-suite-aborted-attempt.txt
                          The first run of the suite, aborted by the tool host after three rows (all three passed). It is not used; the file says so.
  browser-s8-failed-run.txt
                          The failing lines of the s8 runs on the plain worktree before the fix (Chromium, WebKit, Firefox).
  oracle-worktree-copied-page.txt
                          s12 failed J-01 in Chromium and WebKit because the oracle worktree held the new offline page: the failure, the cause
                          and the fix.
  s11-line-breaks.txt, browser-s11-failed-run.txt, browser-s11-rerun.txt
                          The one failing check of the second suite run (s11_story, story-6, Chromium): the cause (CRLF in a form field),
                          the fix, the failing lines, and the runs after the fix.
  tree-A-B.txt, committed-equals-tree-B.txt, post-ci4.sh.txt, verify-committed.py.txt
                          The one-file difference between the tree of the first gates (A) and the tree that the commits hold (B), what ran on
                          which tree, the check that HEAD holds the bytes of tree B, and the two scripts.
  cleanup.txt, cleanup.sh.txt
                          Task 3: the worktrees, the links of rustup, the scratch folders, and the script that removed them. The script ran twice;
                          the first run did the work and its output was lost, and the head of cleanup.txt says what I saw before and why.
  ci-linux-failure.txt    The first run of GitHub on the pushed head: the Tests workflow failed in one job, on Linux (two tests of the proxy helper). The
                          lines of the log, the cause (a macOS-only path), the fix (44152a01) and the checks of the fix.
  commits.txt             The six commits that no remote had before the push (hook, inventory row, scenario, defaults, offline page, tooling): files,
                          author and committer, and the scan for AI co-author lines. The commit of this folder comes after them. The runs of GitHub
                          on the pushed head are on the Actions page of the repository; a commit cannot hold the result of its own run.
