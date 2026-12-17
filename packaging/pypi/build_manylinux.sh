#!/usr/bin/env bash
# Build the Linux wheel inside a manylinux container.
#
# A binary that is built on a current Linux needs a current glibc and so does not start on an older
# distribution. The manylinux_2_28 image has glibc 2.28, so the wheel runs on every Linux from
# Debian 10, Ubuntu 18.10 and RHEL 8 on. maturin checks the symbols of the binary against that
# tag and fails the build when the binary needs more.
#
# The release workflow runs this script in the image. It runs the same way on a developer machine:
#
#     docker run --rm -v "$PWD":/io -e MATURIN_VERSION=1.16.0 \
#       quay.io/pypa/manylinux_2_28_x86_64 bash /io/packaging/pypi/build_manylinux.sh
#
# Inputs, as environment variables:
#   MATURIN_VERSION  the maturin release to install (required)
#   OUT_DIR          where the wheel goes (default: dist/ in the repository)
#   CARGO_TARGET_DIR the build folder (default: /tmp/aiia-target, outside the mounted repository,
#                    so that the host gets no root-owned folder)
#
# The page build must be in crates/ai-intervention-agent/assets/wasm before this script runs. The
# binary embeds it. `smoke_wheel.py` finds a binary that was built without it.
set -euo pipefail

: "${MATURIN_VERSION:?set MATURIN_VERSION to the maturin release to install}"

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
out="${OUT_DIR:-$repo/dist}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/aiia-target}"

# The toolchain comes from rust-toolchain.toml, so the version of Rust is written in one place.
# rustup itself comes from a fixed release and is checked against a hash before it runs. The script
# at sh.rustup.rs would run whatever the server serves on the day. To move to a newer rustup, change
# the version and both hashes. A hash is the content of the file next to rustup-init:
#   https://static.rust-lang.org/rustup/archive/<version>/<target>/rustup-init.sha256
rustup_version=1.29.4
case "$(uname -m)" in
  x86_64)
    rustup_target=x86_64-unknown-linux-gnu
    rustup_sha256=dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13
    ;;
  aarch64)
    rustup_target=aarch64-unknown-linux-gnu
    rustup_sha256=62688ed6e38d7331725d3d7d6029811188350be85d74f07f6edf22929a8a9125
    ;;
  *)
    echo "build_manylinux.sh: there is no pinned rustup-init for $(uname -m)" >&2
    exit 1
    ;;
esac
# The file must be called rustup-init: rustup looks at the name that it was started with, and under any other name
# (mktemp makes tmp.XXXX) it runs as a proxy and stops with "unknown proxy name".
rustup_dir="$(mktemp -d)"
rustup_init="$rustup_dir/rustup-init"
curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location \
  --output "$rustup_init" \
  "https://static.rust-lang.org/rustup/archive/${rustup_version}/${rustup_target}/rustup-init"
echo "${rustup_sha256}  ${rustup_init}" | sha256sum --check --quiet -
chmod +x "$rustup_init"
"$rustup_init" -y --profile minimal --default-toolchain none --no-modify-path
rm -rf "$rustup_dir"
export PATH="$HOME/.cargo/bin:$PATH"
cd "$repo"
rustup toolchain install --profile minimal --no-self-update

python=/opt/python/cp312-cp312/bin/python
# The container runs as root and is thrown away, so pip's notice about running as root is noise.
"$python" -m pip install --quiet --disable-pip-version-check --root-user-action=ignore \
  "maturin==${MATURIN_VERSION}"

cd "$repo/packaging/pypi"
/opt/python/cp312-cp312/bin/maturin build --release --locked \
  --compatibility manylinux_2_28 --out "$out"
