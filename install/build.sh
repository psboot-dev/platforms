#!/bin/sh
# psboot-install, the platforms' installer, static on musl. Its TLS has C in it: musl-gcc (Debian's and Ubuntu's
# musl-tools) compiles it.
# Usage: install/build.sh x86_64|aarch64 -> target/<arch>-unknown-linux-musl/release/psboot-install
set -eu
cd "$(dirname "$0")/.."
m=$1-unknown-linux-musl
rustup component add rust-src
rustup target add "$m"
export RUSTC_BOOTSTRAP=1
# The time built into it: a caller that wants the same psboot-install of other commits gives one.
: "${SOURCE_DATE_EPOCH:=$(git log -1 --format=%ct 2> /dev/null)}"
export SOURCE_DATE_EPOCH
env "CC_$1_unknown_linux_musl=musl-gcc" RUSTFLAGS="-C force-unwind-tables=no -C relocation-model=static" \
    cargo build --locked --release -p psboot-install --target "$m" \
    -Z build-std=std,panic_abort -Z build-std-features=optimize_for_size
