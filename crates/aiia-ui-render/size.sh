#!/bin/bash
# Prints the size of the render pipeline as the page would ship it.
#
# The crate is a library, so this builds a wrapper with one exported function in a temporary
# folder and runs the steps of `architecture.md` section 11 on it: cargo with the `release-wasm`
# profile, wasm-bindgen, `wasm-opt -Oz` and `brotli -q 11`. The wrapper adds the glue of one
# function, which is about 2 KB after brotli, and nothing else.
#
# Usage: crates/aiia-ui-render/size.sh
# Set CARGO_NET_OFFLINE=true to build from the local registry. Set AIIA_SIZE_DIR to keep the files.
set -euo pipefail

crate="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$crate/../.." && pwd)"
work="${AIIA_SIZE_DIR:-$(mktemp -d "${TMPDIR:-/tmp}/aiia-ui-render-size.XXXXXX")}"
share=150000

pinned="$(sed -n 's/^wasm-bindgen = "=\(.*\)"$/\1/p' "$root/Cargo.toml")"
found="$(wasm-bindgen --version | awk '{print $2}')"
if [ "$pinned" != "$found" ]; then
  echo "wasm-bindgen CLI is $found but the workspace pins $pinned" >&2
  exit 1
fi

mkdir -p "$work/src" "$work/out"
# The lock of the workspace picks the versions of comrak and its crates, as in the real build.
cp "$root/Cargo.lock" "$work/Cargo.lock"
cat >"$work/Cargo.toml" <<EOF
[package]
name = "ui-render-size"
version = "0.0.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
aiia-ui-render = { path = "$crate" }
wasm-bindgen = "=$pinned"

[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
strip = true

[profile.release-wasm]
inherits = "release"
opt-level = "z"
panic = "abort"
strip = "debuginfo"

[workspace]
EOF
cat >"$work/src/lib.rs" <<'EOF'
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn render(markdown: &str) -> String {
    aiia_ui_render::render(markdown).html
}
EOF

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$work/target}"
(cd "$work" && cargo build --target wasm32-unknown-unknown --profile release-wasm)
built="$CARGO_TARGET_DIR/wasm32-unknown-unknown/release-wasm/ui_render_size.wasm"

wasm-bindgen --target web --out-dir "$work/out" "$built"
wasm-opt -Oz \
  --enable-bulk-memory --enable-sign-ext --enable-nontrapping-float-to-int \
  --enable-reference-types --enable-multivalue --enable-mutable-globals \
  -o "$work/out/opt.wasm" "$work/out/ui_render_size_bg.wasm"
brotli -q 11 -f -o "$work/out/opt.wasm.br" "$work/out/opt.wasm"
brotli -q 11 -f -o "$work/out/glue.js.br" "$work/out/ui_render_size.js"

bytes() { wc -c <"$1" | tr -d ' '; }
module_br="$(bytes "$work/out/opt.wasm.br")"
glue_br="$(bytes "$work/out/glue.js.br")"
total=$((module_br + glue_br))

printf '%-34s %8s B\n' "module after wasm-bindgen" "$(bytes "$work/out/ui_render_size_bg.wasm")"
printf '%-34s %8s B\n' "module after wasm-opt -Oz" "$(bytes "$work/out/opt.wasm")"
printf '%-34s %8s B\n' "module after brotli -q 11" "$module_br"
printf '%-34s %8s B\n' "glue after brotli -q 11" "$glue_br"
printf '%-34s %8s B\n' "total after brotli" "$total"
printf '%-34s %8s B\n' "share of the 430 KB budget" "$share"
printf 'wasm-opt %s, brotli %s, %s\n' \
  "$(wasm-opt --version | awk '{print $3}')" "$(brotli --version | awk '{print $2}')" "$(rustc --version)"
if [ "$total" -gt "$share" ]; then
  echo "over the share: keep the vendored marked.js and drive it from Rust (saves about 106 KB)" >&2
  exit 1
fi
