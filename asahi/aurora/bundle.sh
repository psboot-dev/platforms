#!/bin/sh
# The Aurora kernel bundle (README): kernel.sh's kernel, Aurora Silicon's with fs-verity, as psboot's kernel bundle, as
# ../bundle.sh makes the Asahi ones. It has no hook, so no fairydust, no signature and no layer of packages on a new
# system: root names it for a trial. A system with the Asahi bundle's layer keeps it, without what is for sound. A Mac
# boots it with boot.sh's boot.bin alone: that kernel wants Aurora's device trees and its own m1n1 (Aura). For Touch ID on
# EL 10 it has touchid.sh's packages, which aurora-touchid installs.
# Usage: aurora/bundle.sh <bundle-make> <psboot-install, aarch64> <kernel.sh's directory> <touchid.sh's> <out>
# FEDORA=, PODMAN= as rpms.sh has them
set -eu
here=$(cd "$(dirname "$0")" && pwd)
make=$(realpath "$1")
installer=$(realpath "$2")
kernel=$(realpath "$3")
touchid=$(realpath "$4")
out=$(realpath -m "$5")
w=$(mktemp -d)
trap 'rm -rf "$w"' EXIT
# uboot-aurora for the GPL's text, which the kernel's packages leave out.
"$here/rpms.sh" "$w/rpms" uboot-aurora
modules=$kernel/usr/lib/modules
v=$(ls "$modules")
# As ../bundle.sh has it, but for Aurora's GPU driver: the symbol Asahi's kernels lack, by which an image's own kernel
# is native.
for o in ARCH_APPLE=y ARM64_16K_PAGES=y KEXEC_FILE=y DRM_AURORA NVME_APPLE APPLE_DOCKCHANNEL BRCMFMAC EROFS_FS OVERLAY_FS \
    FS_VERITY=y; do
    case $o in
        *=*) grep -qx "CONFIG_$o" "$modules/$v/config" ;;
        *) grep -qE "^CONFIG_$o=(y|m)$" "$modules/$v/config" ;;
    esac || { echo "kernel-aurora $v: no CONFIG_$o" >&2 && exit 1; }
done
# The Secure Enclave's driver writes to storage macOS shares as soon as it loads. No alias names it, so nothing loads it
# but image/'s aurora-sep, once it is asked to.
[ -n "$(find "$modules/$v" -name 'apple-sep.ko*')" ] && ! grep -q ' apple_sep$' "$modules/$v/modules.alias" ||
    { echo "kernel-aurora $v: apple_sep is not a module that only modprobe loads" >&2 && exit 1; }
# By its name rpm-sysext takes the layer for the Asahi bundle's until it has made this one. Without this file it takes the
# layer off, and EL's own Mesa knows no Apple GPU.
packages=run/sysext-packages.d/50-psboot-asahi.toml
mkdir -p "$w/${packages%/*}"
awk 'BEGIN { RS = ""; ORS = "\n\n" } !/speakersafetyd|asahi-audio/' "$here/../platform/$packages" > "$w/$packages"
grep -q '^replace = \["mesa-' "$w/$packages" || { echo "$packages: no Mesa" >&2 && exit 1; }
# Touch ID, off until it is asked for: its units' conditions as the image has them.
cp -r "$here/image/usr/lib/." "$w/run/"
mkdir -p "$w/run/psboot-kernel/bin"
cp -r "$touchid" "$w/run/psboot-kernel/touchid"
cp "$here/aurora-touchid" "$w/run/psboot-kernel/bin/"
read -r tag sha < "$here/../rpm-sysext.rev"
curl -sSfL --retry 3 -o "$w/run/psboot-kernel/bin/rpm-sysext" \
    "https://github.com/eseiker/rpm-sysext/releases/download/$tag/rpm-sysext-aarch64"
echo "$sha  $w/run/psboot-kernel/bin/rpm-sysext" | sha256sum --quiet -c
chmod 0755 "$w/run/psboot-kernel/bin/rpm-sysext"
PSBOOT_BUNDLE_NATIVE=CONFIG_DRM_AURORA PSBOOT_BUNDLE_ESP=vendorfw/firmware.cpio PSBOOT_BUNDLE_UPDATER=$installer \
    PSBOOT_BUNDLE_RUN=$w/run \
    "$make" "$modules" "$out"
release=$(sed -n 's|.*/releases/download/\([^/]*\)/kernel-aurora-core-.*|\1|p' "$here/rpms.rev")
{
    echo "kernel-aurora $v: GPL-2.0-only; https://github.com/aurora-silicon/linux at the commit that"
    echo "https://github.com/aurora-silicon/fedora-aurora/tree/$release/packages/kernel-aurora names,"
    echo "built by that recipe with CONFIG_FS_VERITY=y and the GPU driver's name as Asahi has it: asahi/aurora/kernel.sh in"
    echo "https://github.com/psboot-dev/platforms"
    echo "touchid/ (each package names its licence: GPL-2.0, LGPL-2.1, MIT): built by the recipes of the same tree"
    echo "rpm-sysext $tag: Apache-2.0 OR MIT; https://github.com/eseiker/rpm-sysext/tree/$tag"
    echo
    cat "$w/rpms/usr/share/licenses/uboot-aurora/gpl-2.0.txt"
} > "$out/LICENSES"
