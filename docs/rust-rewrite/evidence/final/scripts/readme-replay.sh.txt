# original first line: #!/bin/bash
# Replay the Quick start of README.md from a clean clone of the branch, with its own cargo install root.
#
# usage: readme-replay.sh <replay folder> <source repo>
#
# Every step writes its log to <replay folder>/logs/<step>.log and one line to <replay folder>/steps.tsv
# (step, exit code, seconds). The script stops at the first step that fails. It never touches ~/.cargo/bin:
# CARGO_INSTALL_ROOT points into the replay folder. The cargo registry cache of the machine is shared.
set -u
RR="$1"
SRC="$2"
CLONE="$RR/ai-intervention-agent"
mkdir -p "$RR/logs"
export CARGO_INSTALL_ROOT="$RR/root"
export PATH="${REPLAY_PATH_PREFIX:+$REPLAY_PATH_PREFIX:}$RR/root/bin:$PATH"
export CARGO_BUILD_JOBS=8
export CARGO_TERM_COLOR=never
export NO_COLOR=1
: > "$RR/steps.tsv"

step() {
  local name="$1"
  shift
  local t0 t1 code
  t0=$(date +%s)
  "$@" > "$RR/logs/$name.log" 2>&1
  code=$?
  t1=$(date +%s)
  printf '%s\t%s\t%s\n' "$name" "$code" "$((t1 - t0))" >> "$RR/steps.tsv"
  if [ "$code" -ne 0 ]; then
    echo "STOPPED at $name with exit $code" >> "$RR/steps.tsv"
    exit "$code"
  fi
}

in_clone() { (cd "$CLONE" && "$@"); }

step 01-clone git clone --branch rust-rewrite --single-branch "$SRC" "$CLONE"
step 02-rustup-toolchain-install in_clone rustup toolchain install
step 03-install-wasm-bindgen-cli cargo install wasm-bindgen-cli --version 0.2.130 --locked
step 04-wasm-opt-present wasm-opt --version
step 05-build-ui in_clone cargo xtask build-ui
step 06-install-binary in_clone cargo install --locked --path crates/ai-intervention-agent
step 07-binary-version "$RR/root/bin/ai-intervention-agent" --version
step 08-alternative-build in_clone cargo build --release -p ai-intervention-agent
echo "ALL STEPS DONE" >> "$RR/steps.tsv"
