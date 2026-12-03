# Brief W26-d: the VS Code extension against the Rust server (third run: the page of documentation)

Slice name: `vscode-connect`. Branch: `rust-rewrite-vscode-connect`. Read `docs/rust-rewrite/worker-guide.md` first. Finish within 45 minutes.

## Where the last run ended

The harness and its fixes are committed, and the real VS Code suite has run: three tests, three runs for each server (`git log --format=%B -n 3`; VS Code 1.148.0, `--vscode-path "/Applications/Visual Studio Code.app/Contents/MacOS/Code"`), all of them pass, and the 15 kinds of request are the same on both servers. The run of `run.sh` showed three runs in a row with one flake (P15), which a fix removed. What is missing is the page `docs/rust-rewrite/api/vscode-connect.md`: it still says that the real VS Code suite "was written and dry-run but not run", and it holds no table of the final run.

## What to do now

1. Run `tools/vscode-connect/run.sh` once more on the current binary (`cargo build -p ai-intervention-agent` first) and `tools/vscode-connect/report.mjs --markdown <run folder>`. Put the table of the run into the page, with the date, the commit of the tree and the totals (checks, pass, same, known differences, skipped with the reason).
2. Replace each stale statement in the page: the real VS Code run (what it ran, the version of VS Code, the three tests, the six runs, how to run it by hand with `--vscode-path`), the section "What no check reaches" (the real VS Code is now reached for the three things the suite checks), the section "Quirks of the harness" (add the three runner problems of the commit `fix(vscode-connect): the real VS Code suite runs`).
3. Add the decision rows to `docs/rust-rewrite/decisions/vscode-connect.tsv` (use `AIIA_SLICE=vscode-connect tools/decide.sh`), and run the repository hooks by committing (never `--no-verify`).
4. Write the report: goal, what ran with the numbers, the findings (the two `Vary`/compression differences), what no check reaches, the branch and the last commit.

Do not change the harness unless a check fails. The rules and scope of the earlier briefs stay.
