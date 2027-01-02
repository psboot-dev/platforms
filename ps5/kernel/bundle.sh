#!/bin/bash
# The platform kernel's bundle (README), made by bundle/make (BUNDLE_MAKE=<file>: the program, default <boot>/bundle-make):
# the PS5's kernel arguments (platform/cmdline), its Cyan Skillfish firmware uncompressed (amdgpu writes into it) from <firmware>, a
# linux-firmware tree, platform/run with the modprobe.d beside <modules> (kernel/build.sh's, moal's options), and from
# <boot>, stage1/build.sh's output, psboot.efi with uboot-shim, psbootctl, ps5-install, which is the updater, and
# psboot-ps5. PSBOOT_BUNDLE_IMAGE=<reference> and PSBOOT_BUNDLE_SIGNER=<workflow> are bundle-make's: what the bundle's
# list is signed as, and by whom. Its LICENSES: this kernel's (kernel/obs.sh's beside <modules>, when it is from there)
# and the firmware's lines before <boot>'s.
# Usage: kernel/bundle.sh <modules, with <version>/vmlinuz> <out> <firmware> <boot>
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MODULES="$(realpath "$1")"
OUT="$2"
FW="$3"
BOOT="$4"
W="$(mktemp -d)"
trap 'rm -rf "$W"' EXIT

mkdir -p "$W/firmware/amdgpu"
for f in "$FW"/amdgpu/cyan_skillfish*; do
    [ -e "$f" ] || continue
    n="$(basename "$f")"
    case "$n" in
        *.xz) xz -dc "$(readlink -f "$f")" > "$W/firmware/amdgpu/${n%.xz}" ;;
        *.zst) zstd -q -dc "$(readlink -f "$f")" > "$W/firmware/amdgpu/${n%.zst}" ;;
        *) install -m 0644 "$(readlink -f "$f")" "$W/firmware/amdgpu/$n" ;;
    esac
done
compgen -G "$W/firmware/amdgpu/cyan_skillfish*" >/dev/null || { echo "no Cyan Skillfish firmware in $FW/amdgpu" >&2; exit 1; }

cp -a "$ROOT/platform/run" "$W/run"
mkdir -p "$W/run/modprobe.d"
for f in "$(dirname "$MODULES")"/modprobe.d/*; do
    [ ! -f "$f" ] || install -m 0644 "$f" "$W/run/modprobe.d/$(basename "$f" .conf).conf"
done

# What rpm-sysext reads, where the kernel is an RPM (kernel/obs.sh): for the system that runs, and for its next start.
tag="${PSBOOT_BUNDLE_IMAGE:-}" tag="${tag##*:latest-}" sysext=()
for f in "$(dirname "$MODULES")"/*.rpm; do
    [ -f "$f" ] || continue
    mkdir "$W/run/sysext-packages.d"
    sed "s/@RPM@/${f##*/}/; s/@TAG@/$tag/; s/@FAMILY@/${tag%%[-0-9]*}/" "$ROOT/platform/sysext-packages.toml" > "$W/sysext-packages.toml"
    cp "$W/sysext-packages.toml" "$W/run/sysext-packages.d/50-psboot-ps5.toml"
    cp "$f" "$W/run/sysext-packages.d/"
    sysext=("$W/sysext-packages.toml" "$f")
done

install -D -m 0755 "$BOOT/psboot-ps5" "$W/run/psboot-kernel/bin/psboot-ps5"
ln -s ../update "$W/run/psboot-kernel/bin/ps5-install"

# As kernel/build.sh names OGC's.
case "$(ls "$MODULES")" in *-ogc*) export OGC=1 ;; esac
{
    echo "The kernel, its modules and its firmware, by ps5/kernel/bundle.sh of https://github.com/${GITHUB_REPOSITORY:-psboot-dev/platforms}:"
    echo
    if [ -f "$(dirname "$MODULES")/LICENSES" ]; then
        cat "$(dirname "$MODULES")/LICENSES"
    else
        "$ROOT/kernel/licenses.sh" kernel/os.config
    fi
    echo "Cyan Skillfish firmware: AMD's (the text amdgpu below); https://gitlab.com/kernel-firmware/linux-firmware, amdgpu/, from Fedora's amd-gpu-firmware"
    echo
    cat "$BOOT/LICENSES"
} > "$W/LICENSES"

PSBOOT_BUNDLE_NATIVE=CONFIG_X86_PS5 PSBOOT_BUNDLE_CMDLINE="$ROOT/platform/cmdline" \
    PSBOOT_BUNDLE_FIRMWARE="$W/firmware" PSBOOT_BUNDLE_RUN="$W/run" PSBOOT_BUNDLE_UPDATER="$BOOT/ps5-install" \
    PSBOOT_BUNDLE_PSBOOTCTL="$BOOT/psbootctl" PSBOOT_BUNDLE_EFI="$BOOT/psboot.efi" \
    PSBOOT_BUNDLE_FILES="$W/LICENSES ${sysext[*]}" \
    "${BUNDLE_MAKE:-$BOOT/bundle-make}" "$MODULES" "$OUT"
