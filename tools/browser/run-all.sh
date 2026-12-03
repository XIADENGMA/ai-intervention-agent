#!/usr/bin/env bash
# Run every browser test of the page, one after another, and say which checks failed.
#
# usage: tools/browser/run-all.sh [--engines chromium,webkit] [--only s1_foundation,s2_live]
#                                 [--skip s1b_server] [--work DIR]
#
# For each engine, in the order given (Chromium first, then WebKit), it runs each script
# `tools/browser/s*.mjs` in the order of its slice number, then each `tools/browser/g_*.mjs` in the
# order of its name. A script gets its own work folder
# (`AIIA_BROWSER_WORK=<work>/<engine>/<script>`), so no two runs share a state directory.
# The scripts never run at the same time: the oracle answers 429 to a client that asks too fast.
#
# It prints one line per script, `name engine passed/total`, and under it each failing check.
# The full output of a script is in `<work>/<engine>/<script>.log`. The exit status is 1 when a
# check failed or a script stopped without its summary line, and 0 when every check passed.
#
# Prerequisites are in `tools/ui-dev/README.md`: `cargo xtask build-ui`, Playwright 1.64.0 in
# `/private/tmp/aiia-pw` and `AIIA_ORACLE_PYTHON`. The scripts `s1b_server.mjs`, `s8_notify.mjs`
# and `s11_story.mjs` also start the Rust server, so run `cargo build -p ai-intervention-agent`
# after the build of the page. `s11_story.mjs` starts no oracle.

set -u

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
engines="chromium,webkit"
only=""
skip=""
work="${AIIA_BROWSER_RUNS:-/private/tmp/aiia-browser-runs}"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --engines) engines="$2"; shift 2 ;;
    --only) only="$2"; shift 2 ;;
    --skip) skip="$2"; shift 2 ;;
    --work) work="$2"; shift 2 ;;
    -h | --help) sed -n '2,/^$/p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [ -z "${AIIA_ORACLE_PYTHON:-}" ]; then
  echo "AIIA_ORACLE_PYTHON is not set" >&2
  exit 2
fi

in_list() { # in_list NAME "a,b,c"
  case ",$2," in *",$1,"*) return 0 ;; *) return 1 ;; esac
}

scripts=()
while IFS= read -r file; do
  name="$(basename "$file" .mjs)"
  if [ -n "$only" ] && ! in_list "$name" "$only"; then continue; fi
  if [ -n "$skip" ] && in_list "$name" "$skip"; then continue; fi
  scripts+=("$name")
done < <(
  # The slice number first (s2 before s10), then the name (s1_foundation before s1b_server).
  # The scripts of the gap jobs (`g_*.mjs`) follow the slices, in the order of their names.
  {
    ls "$repo"/tools/browser/s*.mjs |
      awk -F/ '{ match($NF, /^s[0-9]+/); printf "%05d %s\n", substr($NF, 2, RLENGTH - 1), $0 }' |
      LC_ALL=C sort | cut -d' ' -f2-
    ls "$repo"/tools/browser/g_*.mjs 2>/dev/null | LC_ALL=C sort
  }
)

if [ "${#scripts[@]}" -eq 0 ]; then
  echo "no script to run" >&2
  exit 2
fi

mkdir -p "$work"
status=0

IFS=',' read -r -a engine_list <<<"$engines"
for engine in "${engine_list[@]}"; do
  mkdir -p "$work/$engine"
  for name in "${scripts[@]}"; do
    folder="$work/$engine/$name"
    log="$work/$engine/$name.log"
    mkdir -p "$folder"
    AIIA_BROWSER_WORK="$folder" node "$repo/tools/browser/$name.mjs" --engine "$engine" >"$log" 2>&1
    code=$?
    # Each check prints `[engine] row pass|FAIL  name (detail)`. The last lines say `N of M checks
    # pass`. A script that stops early has no such line.
    summary="$(grep -E '^[0-9]+ of [0-9]+ checks pass' "$log" | tail -1)"
    if [ -n "$summary" ]; then
      passed="$(echo "$summary" | awk '{print $1}')"
      total="$(echo "$summary" | awk '{print $3}')"
      note=""
      if [ "$passed" != "$total" ] || [ "$code" -ne 0 ]; then status=1; fi
    else
      passed="$(grep -cE '^\[[a-z]+\] .* pass  ' "$log")"
      failed="$(grep -cE '^\[[a-z]+\] .* FAIL  ' "$log")"
      total=$((passed + failed))
      note=" (stopped without a summary, exit $code)"
      status=1
    fi
    echo "$name $engine $passed/$total$note"
    if [ "$passed" != "$total" ] || [ -n "$note" ]; then
      grep -E '^\[[a-z]+\] .* FAIL  ' "$log" | sed 's/^/  /'
      if [ -n "$note" ]; then
        tail -5 "$log" | sed 's/^/  | /'
      fi
    fi
  done
done
exit "$status"
