#!/bin/sh
# m1n1/boot.bin for bundle.sh's kernel on a Mac with an M1, M2 or M3, put together as Aurora's update-aura does it: Aura
# (their m1n1) as stage 2, of rpms.rev, that kernel's device trees and their U-Boot. Stage 1 and the rest of the ESP
# stay as psboot's installer left them. No M4 or later: there stage 1 is another, and the kernel refuses kexec. Their
# U-Boot starts EFI/BOOT/BOOTAA64.EFI by a boot command of its own, not ../bootcmd.cmd: psboot has no firmware for
# Wi-Fi in its menu. Aura leaves the Secure Enclave to that kernel's driver, for Touch ID.
# Usage: aurora/boot.sh <kernel.sh's directory> <out>   <out>/m1n1/boot.bin and <out>/LICENSES
# RPMS=<dir>  the two packages' files, in place of fetching them; FEDORA=, PODMAN= as rpms.sh has them
# Their U-Boot's commit, later than their package's: it turns the caches on early, 1.5 s of an M2 Pro's start.
uboot_rev=0a7f04607de6435dd3ccbd2a66d660b2daab7660
set -eu
here=$(cd "$(dirname "$0")" && pwd)
kernel=$(realpath "$1")
mkdir -p "$2/m1n1"
out=$(realpath "$2")
w=$(mktemp -d)
trap 'rm -rf "$w"' EXIT
[ -n "${RPMS:-}" ] || "$here/rpms.sh" "${RPMS:=$w/rpms}" aura uboot-aurora
aura=$RPMS/usr/lib/aurora-boot/aura.bin
# Built here with u-boot.config: without preboot, by which every start of an M2 Pro or Max scans its USB ports for a
# keyboard (their U-Boot leaves the Mac's own to the system there, and psboot has its own USB), and with EFI variables an
# OS can write, which psboot saves, as with ../u-boot.config.
KEPT='' UBOOT_REPO=https://github.com/aurora-silicon/u-boot UBOOT_REV=$uboot_rev UBOOT_PATCH='' UBOOT_DEFCONFIG=apple_m1 \
    UBOOT_CONFIG=$here/u-boot.config UBOOT_TARGET=u-boot-nodtb.bin sh "$here/../../uefi/build.sh" "$w/u-boot" aarch64
grep -aq '##aura_ver##' "$aura" || { echo "aura.bin: no version of Aura's in it" >&2 && exit 1; }
grep -aq 'U-Boot 20' "$w/u-boot" || { echo "u-boot-nodtb.bin: no U-Boot" >&2 && exit 1; }
# Its name for the store, in UTF-16.
tr -d '\0' < "$w/u-boot" | grep -aq RTStorageVolatile ||
    { echo "u-boot-nodtb.bin: no EFI variables an OS can write" >&2 && exit 1; }
! grep -aq 'preboot=usb start' "$w/u-boot" || { echo "u-boot-nodtb.bin: it still has preboot" >&2 && exit 1; }

mkdir "$w/dtb"
for s in t8103 t8112 t8122 t600 t602 t603; do cp "$kernel"/usr/lib/modules/*/dtb/apple/"$s"*.dtb "$w/dtb/"; done
# By this property Aura seals its log of the boot in the Secure Enclave, and an M2 Pro waits 2.6 s for that at every start.
# Nothing here reads the log. Without it the enclave is left alone until the kernel's driver is loaded. The same length.
grep -q aurora,sep-handoff-version "$w/dtb/t6020-j414s.dtb" ||
    { echo "t6020-j414s.dtb: no aurora,sep-handoff-version to take out" >&2 && exit 1; }
sed -i 's/aurora,sep-handoff-version/aurora,sep-handoff-ignored/' "$w/dtb"/*.dtb
# psboot's logo in place of Aurora's, as ../build.sh gives it to Asahi's m1n1. Aura takes one that comes right after it.
grep -aq logo_256128 "$aura" || { echo "aura.bin: it takes no logo" >&2 && exit 1; }
im=$(command -v magick || command -v convert) || { echo "ImageMagick is needed" >&2 && exit 1; }
{
    printf aura_logo_256128
    for s in 256 128; do "$im" "$here/../artwork/m1n1-$s.png" -background black -flatten -depth 8 rgba:-; done
} > "$w/logo"
n=$(stat -c %s "$w/logo")
[ "$n" = 327696 ] || { echo "logo: $n bytes, not 327696" >&2 && exit 1; }
{
    cat "$aura" "$w/logo" "$w/dtb"/*.dtb
    gzip -9n < "$w/u-boot"
} > "$out/m1n1/boot.bin"

release=$(sed -n 's|.*/releases/download/\([^/]*\)/.*|\1|p' "$here/rpms.rev" | sort -u)
tag=$(sed -n 's/^tag=//p' "$here/kernel.sh")
packages=https://github.com/aurora-silicon/fedora-aurora/tree/$release/packages
{
    echo "What m1n1/boot.bin holds, the licence of each and where its source is. Aura is from Aurora Silicon's RPM"
    echo "of $release (rpms.rev), whose spec file names the commit."
    echo
    echo "Aura, their m1n1, with psboot's logo: MIT AND GPL-2.0-only, parts under their own licences;"
    echo "  https://github.com/aurora-silicon/aura, $packages/aura"
    echo "Apple device trees, without the handoff of the Secure Enclave: GPL-2.0-or-later OR MIT;"
    echo "  https://github.com/aurora-silicon/linux/tree/$tag"
    echo "U-Boot, apple_m1 with u-boot.config: GPL-2.0-or-later;"
    echo "  https://github.com/aurora-silicon/u-boot/tree/$uboot_rev"
    for f in "$RPMS"/usr/share/licenses/aura/* "$RPMS"/usr/share/licenses/uboot-aurora/*; do
        printf '\n==> %s <==\n\n' "${f#"$RPMS"/usr/share/licenses/}"
        cat "$f"
    done
} > "$out/LICENSES"
echo "$out/m1n1/boot.bin: $(ls "$w/dtb" | wc -l) device trees"
