Browser suite rerun on the clean worktree of 745fa13f, after one chromium H-05 miss.
The page binary is the one rebuilt by the later clean make ci, dated Dec 14 20:46:22.
PATH included ~/.cargo/bin. CARGO_TARGET_DIR was unset.
AIIA_ORACLE_ROOT was /private/tmp/aiia-oracle-final.
AIIA_RUST_BINARY was the worktree debug binary.
The worktree stayed clean. Local main was 39fe0a36.

failed-run.txt
    The earlier full suite on the same binary exited 1.
    34 score rows. Only s8_notify chromium was 371/372.
    The failed check is H-05, stored entry not dismissed, fade-in class.
    old 73 ms, Rust 148 ms.
    The bound is 120 ms, or the other page plus 50 ms, and neither delay may reach 400 ms.
    WebKit s8 in that suite passed 372/372.
    The suite log does not store an exit line. The run is the failed suite named in this note.

h05-fade.txt
    Isolated chromium s8 retry: exit 0, 372/372.
    Fade delays: nothing stored old 30 ms Rust 19 ms; stored entry old 14 ms Rust 93 ms; non-JSON old 28 ms Rust 99 ms.
    That retry log has two K-02 console summaries. The first says 0 unallowed errors.
    The second says 3 unallowed errors, after a truncated repeat of the allowed tail.
    The full rerun did not repeat that second summary.

run-all.txt
    Full suite rerun: started 2026-12-14T16:07:59Z, ended 2026-12-14T18:00:07Z, exit 0.
    Load at start was 3.40.
    34 score rows, each score full, no skip, no FAIL.
    The score lines match fork-20261214-recheck/run-all.txt.
    Every K-02 line that opened a Rust page reports 0 unallowed errors, warnings, and page errors.
    Each of the 34 detail logs has one K-02 console summary and no FAIL line.
    Chromium H-05 fade: nothing stored old 43 ms Rust 0 ms; stored entry old 39 ms Rust 46 ms; non-JSON old 68 ms Rust 48 ms.
    WebKit H-05 fade: nothing stored old 7 ms Rust 11 ms; stored entry old 6 ms Rust 13 ms; non-JSON old 9 ms Rust 13 ms.
    The 148 ms miss did not repeat. The check bound was not changed. No product file changed.
    The worktree stayed clean.

The review of 39fe0a36 is recorded here.
diff-comb --commit 39fe0a36: coverage 6/7, no findings, receipt 20261214T130110Z-526dac7e.
make-ci.txt was skipped as too large.
A hand check of that log matched 413 ok, pytest 6695 passed and 2 skipped, brotli 423400.
The report does not print the process exit code.
