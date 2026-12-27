#!/bin/bash
# web/psboot-aarch64, static, from psboot's source in web/psboot (a checkout at ../psboot.rev), and web/'s npm packages.
set -euo pipefail
cd "$(dirname "$0")/psboot"
sh .github/rust.sh
export PATH="$HOME/.cargo/bin:$PATH"
rustup target add aarch64-unknown-linux-musl
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
    cargo build --locked --release -p psboot --features handoff --target aarch64-unknown-linux-musl
cd ..
cp psboot/target/aarch64-unknown-linux-musl/release/psboot psboot-aarch64
npm ci --ignore-scripts --no-audit --no-fund
