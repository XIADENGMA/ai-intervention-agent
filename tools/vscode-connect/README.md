# VS Code connection checks

These checks prove that the unchanged VS Code extension (`packages/vscode`) works with the Rust server. Every check runs against the Rust server, and against the Python oracle when there is one. The report puts the two answers side by side.

`run.sh` runs the steps and prints one line for each check:

```text
tools/vscode-connect/run.sh [--out DIR] [--only host|page|cors]... [--engine chromium|webkit]... [--serial] [--runs N]
```

## The steps

| Step | File | What it does |
| --- | --- | --- |
| `host` | `host.mjs` | Runs the host code of the extension in Node against each server, with a fake `vscode`. No browser. |
| `page` | `page.mjs`, `panel.mjs`, `proxy.mjs` | Opens the panel of the extension in Chromium and WebKit, wired as VS Code wires it. |
| `cors` | `cors.mjs` | Sends the headers of a panel from Node to every route and checks the CORS answer. |
| report | `report.mjs` | Sets the answers of the two servers side by side, one line for each check. `known.json` explains each difference that is on purpose. |

`ext.mjs` builds the extension with its own `tsc` and runs it against a fake `vscode`. `selftest.mjs` tests the harness itself: `node --test tools/vscode-connect/selftest.mjs`. `host/run.mjs` runs `host/rust-server.test.js` in a real VS Code.

## The oracle is optional

The Python product is no longer in this branch. The oracle is that product at the tag `python-oracle-final`. To compare with it, make a worktree of the tag once and keep it:

```text
git worktree add /private/tmp/aiia-oracle python-oracle-final
(cd /private/tmp/aiia-oracle && uv sync --frozen --no-install-project --no-dev)
export AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle
export AIIA_ORACLE_PYTHON=/private/tmp/aiia-oracle/.venv/bin/python
```

The `uv sync` line puts the packages of the old product (Flask, FastMCP and others) in `/private/tmp/aiia-oracle/.venv`, and `AIIA_ORACLE_PYTHON` names the Python of that environment. Do not use the `.venv` of this checkout: its lock file holds the development tools only, so `uv sync` here removes the packages of the oracle.

Without the variable the oracle side of each check says `skip`, the run prints why, and the report counts the skips apart from the passes. The Rust checks run on the Rust server alone. The exit code is 0 when no check failed, no check differs from the oracle without a reason in `known.json`, and no step died without a result.

## Flakes

`--runs N` runs everything N times and names each row that changed from one run to the next. A flake is a fault, in the harness or in a server, and the exit code is 1. It is never a result to accept. When a row flips, find out which of the two it is and fix that. Do not run again until the run is green.

One case is on the list in `page.mjs` (`ORDER_DEPENDENT_LOGS`). P16 compares the set of messages that the page posted to the host. A submit and the `task_changed` event that it causes reach the page on two connections, and no server promises which comes first. If the event comes first, the page already shows the next task when the answer arrives, leaves that form alone and writes `Submitted <id> but <id> is on screen; form left untouched` (`finishSuccessfulSubmit` in `webview-ui.js`). Both orders are right, so that one line is left out of the summary. Every other line still counts.

## Prerequisites

- node 20 or newer.
- The Rust binary: `cargo build -p ai-intervention-agent`. The harness finds it through `CARGO_TARGET_DIR` or `AIIA_RUST_BINARY` and starts it with its own state directory and port. When the binary is the file that cargo writes (`debug/ai-intervention-agent` or `release/ai-intervention-agent` of a target folder), the harness warns if a source file is newer than it. Any other binary (the file inside a wheel, for example) is used as it is and is not compared with the sources.
- Playwright with Chromium and WebKit for the `page` step, in `PLAYWRIGHT_DIR` (default `/private/tmp/aiia-pw`). Without it the page checks are skipped.
- `tsc` from `npm ci` in `packages/vscode`, if no `node_modules` holds one yet.
