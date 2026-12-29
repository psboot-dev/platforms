#!/bin/bash
# A kernel bundle in psboot's own directory (docs/bundle.md, "Live images") in QEMU, by psboot's own test runs
# (tests/qemu/ of its checkout): an entry of a system without a bundle, one with a /boot apart and an ISO image boot on
# it; an entry whose root is not there boots its own kernel.
# Usage: bundle/tests/own.sh <psboot, static> <dir with a kernel and its modules, as psboot's tests/qemu.sh has it> <out>
# Needs PSBOOT_SRC=<psboot's checkout>, e2fsprogs. PSBOOT_FILES=<libpsboot_files.so>: the ISO image; KVM=1: /dev/kvm.
# shellcheck disable=SC2034,SC2154 # psboot's scripts, sourced here, use and set the variables
set -euo pipefail
PSBOOT="$(realpath "$1")" TREE="$(realpath "$2")" OUT="$(realpath -m "$3")"
HERE="$(realpath "$PSBOOT_SRC")/tests"
BUSYBOX="${BUSYBOX:-$(command -v busybox)}"
t() { cargo run -q --locked --manifest-path "$HERE/../Cargo.toml" -p psboot-test -- "$@"; }
b() { cargo run -q --locked --manifest-path "$HERE/../Cargo.toml" -p psboot-build -- "$@"; }
W="$(mktemp -d)"
trap 'kill "$(cat "$W/pid" 2>/dev/null)" 2>/dev/null || true; rm -rf "$W"' EXIT
mkdir -p "$OUT"
for f in setup images disks run; do
    # shellcheck source=/dev/null
    . "$HERE/qemu/$f.sh"
done
# The entries' own kernel, an argument, a file after the initrd.
k="$W/bundle"
mkdir "$k"
cp "$VMLINUZ" "$k/vmlinuz"
echo "file /psboot-test-extra $W/final 644" | t cpio > "$k/bundle.img"
echo psboot-test.own=1 > "$k/cmdline"
echo CONFIG_PSBOOT_TEST_NONE > "$k/native"
{
    printf '%s\n' "mkdir own" "mkdir own/kernel"
    for f in vmlinuz bundle.img cmdline native; do echo "write $k/$f own/kernel/$f"; done
} > "$W/debugfs"
debugfs -w -f "$W/debugfs" "$W/root.img" > /dev/null
# debugfs fails for nothing.
[ "$(debugfs -R "cat own/kernel/native" "$W/root.img" 2> /dev/null)" = CONFIG_PSBOOT_TEST_NONE ]
# A /boot apart: an entry of that root, and one of a root that is not there, whose kernel's configuration is native.
mkdir -p "$W/apart/loader/entries"
cp "$W/root/boot/vmlinuz" "$W/apart/vmlinuz"
ln "$W/apart/vmlinuz" "$W/apart/vmlinuz-1-test"
cp "$W/final.img" "$W/apart/final.img"
echo CONFIG_PSBOOT_TEST_NONE=y > "$W/apart/config-1-test"
for e in split:vmlinuz:LABEL=kroot locked:vmlinuz-1-test:UUID=6b6f6f74-0000-4000-8000-00000000dead; do
    IFS=: read -r name linux root <<< "$e"
    printf '%s\n' "title $name" "linux /$linux" "initrd /final.img" "options console=$CON root=$root psboot-test=$name" \
        > "$W/apart/loader/entries/$name.conf"
done
truncate -s 96M "$W/apart.img"
mkfs.ext4 -q -L kboot -d "$W/apart" "$W/apart.img"

run entry-own "PSBOOT-QEMU-FINAL.*psboot-test=final.* psboot-test.own=1" \
    "psboot.root=LABEL=kroot psboot.entry=test psboot.dir=LABEL=kroot:own"
told entry-own PSBOOT-QEMU-EXTRA || { echo "entry-own: not the bundle's archive"; exit 1; }
WRITTEN="$W/apart.img" run split-own "PSBOOT-QEMU-FINAL.*psboot-test=split.* psboot-test.own=1" \
    "psboot.root=LABEL=kboot psboot.entry=split psboot.dir=LABEL=kroot:own"
WRITTEN="$W/apart.img" run locked-own "PSBOOT-QEMU-FINAL.*psboot-test=locked" \
    "psboot.root=LABEL=kboot psboot.entry=locked psboot.dir=LABEL=kroot:own"
! told locked-own "booting the kernel in" || { echo "locked-own: not its own kernel"; exit 1; }
[ -n "${PSBOOT_FILES:-}" ] || { echo "skipped: iso-own (PSBOOT_FILES)"; exit; }
KEYS=end,ret STEPS="psboot: Advanced:ret;psboot: Boot from file:end,ret;psboot: ISO images:ret;psboot: test.iso:ret;psboot: Kernel arguments for Try psboot test?:ret" \
    run iso-own "PSBOOT-QEMU-FINAL.*psboot-test=iso.* psboot-test.own=1" "psboot.root=LABEL=kroot psboot.dir=LABEL=kroot:own"
told iso-own "booting the kernel in psboot's own directory" || { echo "iso-own: not on psboot's own bundle"; exit 1; }
