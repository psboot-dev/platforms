#!/bin/sh
# m1n1/boot.bin for bundle.sh's kernel on a Mac with an M1, M2 or M3, put together as Aurora's update-aura does it: Aura
# (their m1n1) as stage 2, that kernel's device trees and their U-Boot, of rpms.rev's one snapshot. Stage 1 and the
# rest of the ESP stay as psboot's installer left them. No M4 or later: there stage 1 is another, and the kernel
# refuses kexec. Their U-Boot starts EFI/BOOT/BOOTAA64.EFI by a boot command of its own, not ../bootcmd.cmd: psboot has
# no firmware for Wi-Fi in its menu. Aura takes over the running Secure Enclave for a kernel whose device tree says it can
# go on from there, as these do; it refuses the enclave's writes to the storage macOS shares.
# Usage: aurora/boot.sh <kernel.sh's directory> <out>   <out>/m1n1/boot.bin and <out>/LICENSES
# RPMS=<dir>  the two packages' files, in place of fetching them; FEDORA=, PODMAN= as rpms.sh has them
set -eu
here=$(cd "$(dirname "$0")" && pwd)
kernel=$(realpath "$1")
mkdir -p "$2/m1n1"
out=$(realpath "$2")
w=$(mktemp -d)
trap 'rm -rf "$w"' EXIT
[ -n "${RPMS:-}" ] || "$here/rpms.sh" "${RPMS:=$w/rpms}" aura uboot-aurora
aura=$RPMS/usr/lib/aurora-boot/aura.bin
uboot=$RPMS/usr/lib/aurora-boot/u-boot-nodtb.bin
grep -aq '##aura_ver##' "$aura" || { echo "aura.bin: no version of Aura's in it" >&2 && exit 1; }
grep -aq 'U-Boot 20' "$uboot" || { echo "u-boot-nodtb.bin: no U-Boot" >&2 && exit 1; }
# Every start of an M2 Pro or Max scans its USB ports, a second or more for each: they leave the Mac's own keyboard to the
# system there, and U-Boot then looks for another. psboot has its own. The same length, as it is changed in place.
sed 's/preboot=usb start/preboot=true     /' "$uboot" > "$w/u-boot"
! cmp -s "$uboot" "$w/u-boot" || { echo "u-boot-nodtb.bin: no preboot=usb start to take out" >&2 && exit 1; }

mkdir "$w/dtb"
for s in t8103 t8112 t8122 t600 t602 t603; do cp "$kernel"/usr/lib/modules/*/dtb/apple/"$s"*.dtb "$w/dtb/"; done
{
    cat "$aura" "$w/dtb"/*.dtb
    gzip -9n < "$w/u-boot"
} > "$out/m1n1/boot.bin"

release=$(sed -n 's|.*/releases/download/\([^/]*\)/.*|\1|p' "$here/rpms.rev" | sort -u)
tag=$(sed -n 's/^tag=//p' "$here/kernel.sh")
packages=https://github.com/aurora-silicon/fedora-aurora/tree/$release/packages
{
    echo "What m1n1/boot.bin holds, the licence of each and where its source is. Aura and U-Boot are from Aurora Silicon's"
    echo "RPMs of $release (rpms.rev), and each package's spec file names the commit."
    echo
    echo "Aura, their m1n1: MIT AND GPL-2.0-only, parts under their own licences;"
    echo "  https://github.com/aurora-silicon/aura, $packages/aura"
    echo "Apple device trees: GPL-2.0-or-later OR MIT; https://github.com/aurora-silicon/linux/tree/$tag"
    echo "U-Boot, without its start of USB: GPL-2.0-or-later; https://github.com/aurora-silicon/u-boot,"
    echo "  $packages/uboot-aurora"
    for f in "$RPMS"/usr/share/licenses/aura/* "$RPMS"/usr/share/licenses/uboot-aurora/*; do
        printf '\n==> %s <==\n\n' "${f#"$RPMS"/usr/share/licenses/}"
        cat "$f"
    done
} > "$out/LICENSES"
echo "$out/m1n1/boot.bin: $(ls "$w/dtb" | wc -l) device trees"
