Browser suite on the clean worktree of 21b072d1, 2026-12-14.

2f95938b differs from 21b072d1 only in evidence files.
Command: tools/browser/run-all.sh --work /private/tmp/aiia-browser-runs-20261214b
Oracle: /private/tmp/aiia-oracle-final
Oracle Python: the main checkout .venv, which has Flask.
The clean worktree .venv does not have Flask. A first start with that
Python failed before any check ran. That attempt is not this result.

Exit 0. 34 script-engine rows. Each score is full. No script was skipped.
Every K-02 line that opened a Rust page reports 0 unallowed errors,
warnings, and page errors. s12_pages does not open a page through
openPage, so it prints that it has no K-02 line.
The scores match the previous green run in /tmp/aiia-browser-run-all9.log.
The worktree stayed clean.
Summary: run-all.txt
