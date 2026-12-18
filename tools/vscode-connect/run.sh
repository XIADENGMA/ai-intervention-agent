#!/usr/bin/env bash
# The connection checks of the unchanged VS Code extension, against the Rust server and against the
# Python oracle. It runs steps 2 to 4 of docs/rust-rewrite/briefs/w26-vscode-connect.md and prints
# one line for each check, with the answer of each server side by side.
#
#   tools/vscode-connect/run.sh [--out DIR] [--only host|page|cors]... [--engine chromium|webkit]... [--serial] [--runs N]
#
#   --out DIR       where the logs and the NDJSON files go (default: a new directory in
#                   /private/tmp/aiia-vscode-connect)
#   --only STEP     run one step: host (Node, no browser), page (Chromium and WebKit) or cors
#                   (the CORS answer of every route). Repeat it for more than one.
#   --engine NAME   limit the page step to one engine. Repeat it for more than one.
#   --serial        run the steps one after the other (the default is side by side)
#   --runs N        run everything N times in a row, each run in DIR/run-1, DIR/run-2, and so on.
#                   At the end the report names every row that changed from one run to the next.
#                   Such a row is a flake and the exit code is 1.
#
# What it needs:
#   - node 20 or newer;
#   - the Rust binary: `cargo build -p ai-intervention-agent`, found through CARGO_TARGET_DIR or
#     AIIA_RUST_BINARY. The harness starts it with its own state directory and port;
#   - the oracle: a worktree of the tag python-oracle-final in AIIA_ORACLE_ROOT (make one with
#     `git worktree add /private/tmp/aiia-oracle python-oracle-final`) and in AIIA_ORACLE_PYTHON a
#     Python that imports the baseline. Without them the oracle checks are skipped, and the report
#     counts the skips apart from the passes. The Rust checks run on the Rust server alone;
#   - Playwright with Chromium and WebKit for the page step, in PLAYWRIGHT_DIR (default
#     /private/tmp/aiia-pw). Without it the page checks are skipped;
#   - tsc from `npm ci` in packages/vscode, if no node_modules holds one yet.
#
# The exit code is 0 only if no check failed, no check differs from the oracle without a reason in
# known.json, and no step died without a result.

set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
cd "$repo"

out=""
steps=()
engines=()
serial=0
runs=1
# What a repeated run hands to each single run.
passthrough=()
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out="${2:?--out needs a directory}"; shift 2 ;;
    --only) steps+=("${2:?--only needs host, page or cors}"); passthrough+=(--only "$2"); shift 2 ;;
    --engine) engines+=("${2:?--engine needs chromium or webkit}"); passthrough+=(--engine "$2"); shift 2 ;;
    --serial) serial=1; passthrough+=(--serial); shift ;;
    --runs) runs="${2:?--runs needs a number}"; shift 2 ;;
    -h | --help) awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
if [ "${#steps[@]}" -eq 0 ]; then steps=(host page cors); fi
for step in "${steps[@]}"; do
  case "$step" in host | page | cors) ;; *) echo "unknown step: $step" >&2; exit 2 ;; esac
done
case "$runs" in '' | *[!0-9]* | 0) echo "--runs needs a number of 1 or more" >&2; exit 2 ;; esac

parent="${AIIA_VSC_WORK:-/private/tmp/aiia-vscode-connect}"
export AIIA_VSC_WORK="$parent"
if [ -z "$out" ]; then out="$parent/out-$(date +%Y%m%d-%H%M%S)-$$"; fi
mkdir -p "$out"

# Several runs in a row: each one is a whole new run of this script, with its own directory, state
# and ports. The report at the end sets the rows of the runs side by side.
if [ "$runs" -gt 1 ]; then
  status=0
  dirs=()
  for number in $(seq 1 "$runs"); do
    echo "=== run $number of $runs ==="
    dirs+=("$out/run-$number")
    "${BASH_SOURCE[0]}" --out "$out/run-$number" ${passthrough[@]+"${passthrough[@]}"} || status=1
  done
  echo "=== the $runs runs side by side ==="
  node tools/vscode-connect/report.mjs --compare "${dirs[@]}" || status=1
  exit "$status"
fi

# The Rust binary must exist. A cargo build that is older than the source is a trap, so say so. A binary that cargo did not
# write here (the file inside a wheel, for example) has the file time of whoever built it, which says nothing about this
# checkout, so it is not compared with the sources. Cargo writes `<target dir>/debug/ai-intervention-agent` or
# `<target dir>/release/ai-intervention-agent`, and the target dir is `target` or `CARGO_TARGET_DIR`, wherever that is.
binary="$(node --input-type=module -e 'import { rustBinary } from "./tools/ui-dev/lib.mjs"; console.log(rustBinary());')"
if [ ! -x "$binary" ]; then
  echo "no Rust binary at $binary" >&2
  echo "build it first: cargo build -p ai-intervention-agent (set AIIA_RUST_BINARY to use another)" >&2
  exit 2
fi
case "$binary" in
  */debug/ai-intervention-agent | */release/ai-intervention-agent)
    newer="$(find crates -name '*.rs' -newer "$binary" -print 2>/dev/null | head -n 1 || true)"
    if [ -n "$newer" ]; then
      echo "warning: $newer is newer than the binary $binary; rebuild before you trust the result" >&2
    fi
    ;;
  *)
    echo "note: $binary is not a build that cargo wrote (debug/ or release/ of a target dir); it is not compared with the sources" >&2
    ;;
esac

# The extension is compiled once with its own tool, `tsc -p .`, into a folder outside the repository.
AIIA_VSC_BUILD="$(node --input-type=module -e 'import { compileExtension } from "./tools/vscode-connect/ext.mjs"; console.log(compileExtension(process.argv[1]));' "$out/ext-build")"
export AIIA_VSC_BUILD

echo "out: $out"
echo "rust binary: $binary"
oracle_note="$(node --input-type=module -e 'import { oracleRoot, oraclePython, oracleUnavailable } from "./tools/ui-dev/lib.mjs"; console.log(oracleUnavailable() ? "skipped: " + oracleUnavailable() : "root " + oracleRoot() + ", python " + oraclePython());')"
echo "oracle: $oracle_note"

run_step() {
  local step="$1"
  local extra=()
  if [ "$step" = page ] && [ "${#engines[@]}" -gt 0 ]; then
    for engine in "${engines[@]}"; do extra+=(--engine "$engine"); done
  fi
  if [ "${#extra[@]}" -gt 0 ]; then
    node "tools/vscode-connect/$step.mjs" --out "$out/$step.ndjson" "${extra[@]}"
  else
    node "tools/vscode-connect/$step.mjs" --out "$out/$step.ndjson"
  fi
}

pids=()
names=()
died=()
for step in "${steps[@]}"; do
  rm -f "$out/$step.ndjson"
  if [ "$serial" -eq 1 ]; then
    if ! run_step "$step" >"$out/$step.log" 2>&1; then died+=("$step"); fi
    echo "step $step finished (log: $out/$step.log)"
  else
    run_step "$step" >"$out/$step.log" 2>&1 &
    pids+=("$!")
    names+=("$step")
  fi
done
for index in "${!pids[@]}"; do
  if ! wait "${pids[$index]}"; then died+=("${names[$index]}"); fi
  echo "step ${names[$index]} finished (log: $out/${names[$index]}.log)"
done

files=()
for step in "${steps[@]}"; do files+=("$out/$step.ndjson"); done

status=0
node tools/vscode-connect/report.mjs "${files[@]}" || status=1

# A step that exits non-zero without a single row died before its first check. The report cannot
# show that, so name it here.
if [ "${#died[@]}" -gt 0 ]; then
  for step in "${died[@]}"; do
    if [ ! -s "$out/$step.ndjson" ]; then
      echo "step $step died without a result:" >&2
      tail -n 20 "$out/$step.log" >&2
      status=1
    fi
  done
fi
exit "$status"
