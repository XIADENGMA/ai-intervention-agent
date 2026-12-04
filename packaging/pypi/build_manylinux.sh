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
curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location https://sh.rustup.rs \
  | sh -s -- -y --profile minimal --default-toolchain none --no-modify-path
export PATH="$HOME/.cargo/bin:$PATH"
cd "$repo"
rustup toolchain install --profile minimal --no-self-update

python=/opt/python/cp312-cp312/bin/python
"$python" -m pip install --quiet --disable-pip-version-check "maturin==${MATURIN_VERSION}"

cd "$repo/packaging/pypi"
/opt/python/cp312-cp312/bin/maturin build --release --locked \
  --compatibility manylinux_2_28 --out "$out"
