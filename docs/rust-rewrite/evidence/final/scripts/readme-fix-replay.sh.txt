# original first line: #!/bin/bash
# Run the fix block of Troubleshooting section 26, as the page prints it, in a clean environment that has what the
# Mac of the user has: rustup proxies that point at a missing file, and the Homebrew rust package before the rest.
# Proof that the block ends with no warning and with the stripped binary (20,378,816 bytes).
set -u
RR=/private/tmp/readme-replay2
cd "$RR/ai-intervention-agent" || exit 1
env -i HOME="$HOME" PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$RR/root/bin:/usr/bin:/bin" CARGO_BUILD_JOBS=8 CARGO_TERM_COLOR=never NO_COLOR=1 RR="$RR" bash -c '
echo "--- before the fix"
rustc --print sysroot
echo "--- the block of the page"
export PATH="$(dirname "$(rustup which rustc)"):$PATH"
export DYLD_FALLBACK_LIBRARY_PATH="$(rustc --print sysroot)/lib"   # macOS only, see below
rustc --print sysroot   # now a folder under ~/.rustup/toolchains/
date "+build-ui start %H:%M:%S"
cargo xtask build-ui
echo "build-ui exit $?"
date "+install start %H:%M:%S"
cargo install --locked --path crates/ai-intervention-agent --root "$RR/root-fix" --force
echo "install exit $?"
date "+install end %H:%M:%S"
ls -l "$RR/root-fix/bin/ai-intervention-agent"
"$RR/root-fix/bin/ai-intervention-agent" --version
'
