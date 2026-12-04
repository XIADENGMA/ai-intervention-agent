#!/usr/bin/env bash
# Criterion 1 of docs/rust-rewrite/PLAN.md: the rewrite lives on its own branch in its own worktree,
# and the main directory is as the rewrite found it.
#
# It only reads the main directory (git runs with --no-optional-locks, so it writes no index) and it
# writes no file: the tarball is read through a pipe. It checks that:
#   1. this tree is on branch rust-rewrite and the main repository lists it as a worktree;
#   2. main is still on the commit that the rewrite started from;
#   3. main has the same number of changed paths as when its work in progress was packed;
#   4. the patch of the text files in main equals the patch in docs/rust-rewrite/wip-main/main-wip.tar.gz;
#   5. the eight untracked source files in main equal their copies in the tarball.
#
# The check is a snapshot. It is meant to fail once the owner of main commits that work, and the
# port of the work in progress starts from that commit (see docs/rust-rewrite/wip-main/README.md).
#
# usage: tools/check-main-untouched.sh [MAIN_DIR]
#   MAIN_DIR defaults to $AIIA_MAIN_ROOT, then to /Users/xiadengma/Downloads/arch/ai-intervention-agent.
# exit status: 0 when every check passes, 1 when one fails, 2 when an input is missing.

set -euo pipefail

main="${1:-${AIIA_MAIN_ROOT:-/Users/xiadengma/Downloads/arch/ai-intervention-agent}}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tarball="$here/docs/rust-rewrite/wip-main/main-wip.tar.gz"
base=084c664fab74a7072fad81fa33d6660e46426d87
changed_paths=83

for need in "$main/.git" "$tarball"; do
  [ -e "$need" ] || { echo "missing: $need" >&2; exit 2; }
done

git_main() { git --no-optional-locks -C "$main" "$@"; }
packed_file() { tar -xzOf "$tarball" "wip-main-pack/$1"; }

failed=0
report() { # report ok|FAIL "what" "detail"
  printf '%-5s %s' "$1" "$2"
  [ -n "${3:-}" ] && printf ' (%s)' "$3"
  printf '\n'
  [ "$1" = ok ] || failed=1
}

# 1. the branch and the worktree
branch="$(git -C "$here" rev-parse --abbrev-ref HEAD)"
if [ "$branch" = rust-rewrite ] &&
  git_main worktree list --porcelain | grep -qx "worktree $here"; then
  report ok "this tree is the worktree of branch rust-rewrite" "$here"
else
  report FAIL "this tree is the worktree of branch rust-rewrite" "branch $branch"
fi

# 2. the commit of main
head="$(git_main rev-parse HEAD)"
if [ "$head" = "$base" ]; then
  report ok "main is on the commit the rewrite started from" "${head:0:8}"
else
  report FAIL "main is on the commit the rewrite started from" "now ${head:0:8}, expected ${base:0:8}"
fi

# 3. the number of changed paths
count="$(git_main status --porcelain | wc -l | tr -d ' ')"
if [ "$count" = "$changed_paths" ]; then
  report ok "main has the same number of changed paths" "$count"
else
  report FAIL "main has the same number of changed paths" "now $count, packed $changed_paths"
fi

# 4. the patch of the text files
packed="$(packed_file main-wip.patch | shasum -a 256 | cut -d' ' -f1)"
live="$(git_main diff -- . ':!*.br' ':!*.gz' ':!*.min.js' ':!*.min.css' | shasum -a 256 | cut -d' ' -f1)"
if [ "$packed" = "$live" ]; then
  report ok "the patch of the text files equals the packed patch" "sha256 ${live:0:16}"
else
  report FAIL "the patch of the text files equals the packed patch" "now ${live:0:16}, packed ${packed:0:16}"
fi

# 5. the untracked source files
same=0
total=0
while IFS= read -r name; do
  case "$name" in
    test_*) target="tests/$name" ;;
    *) target="scripts/$name" ;;
  esac
  total=$((total + 1))
  if [ -f "$main/$target" ] && packed_file "untracked/$name" | cmp -s - "$main/$target"; then
    same=$((same + 1))
  else
    echo "      differs or missing: $target" >&2
  fi
done < <(tar -tzf "$tarball" | sed -n 's#^wip-main-pack/untracked/\(.\{1,\}\)$#\1#p')
if [ "$same" = "$total" ] && [ "$total" -gt 0 ]; then
  report ok "the untracked source files equal the packed copies" "$same of $total"
else
  report FAIL "the untracked source files equal the packed copies" "$same of $total"
fi

exit "$failed"
