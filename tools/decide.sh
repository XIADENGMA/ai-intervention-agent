#!/bin/bash
# Append one row to a decision log.
# Usage: tools/decide.sh PHASE DECISION WHY EVIDENCE RESULT
#
# The log is docs/rust-rewrite/decisions.tsv. A worker sets AIIA_SLICE=<slice> and the row goes to
# docs/rust-rewrite/decisions/<slice>.tsv instead, so that parallel branches never edit the same
# lines. The lead joins the files when it merges a branch.
# Tabs and newlines inside an argument become spaces, so the row stays one line.
set -euo pipefail

if [ "$#" -ne 5 ]; then
  echo "usage: $0 PHASE DECISION WHY EVIDENCE RESULT" >&2
  exit 2
fi

root="$(cd "$(dirname "$0")/.." && pwd)"
if [ -n "${AIIA_SLICE:-}" ]; then
  mkdir -p "$root/docs/rust-rewrite/decisions"
  log="$root/docs/rust-rewrite/decisions/${AIIA_SLICE}.tsv"
  [ -f "$log" ] || printf 'ts\tphase\tdecision\twhy\tevidence\tresult\n' >"$log"
else
  log="$root/docs/rust-rewrite/decisions.tsv"
fi
ts="$(date -u +%Y-%m-%dT%H:%M:%SZ)"

clean() { printf '%s' "$1" | tr '\t\n' '  '; }

printf '%s\t%s\t%s\t%s\t%s\t%s\n' \
  "$ts" "$(clean "$1")" "$(clean "$2")" "$(clean "$3")" "$(clean "$4")" "$(clean "$5")" >>"$log"
