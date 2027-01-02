#!/bin/sh
# The Aurora kernel bundle (README): kernel.sh's kernel, Aurora Silicon's with fs-verity, as psboot's kernel bundle, as
# ../bundle.sh makes the Asahi ones. It has no hook, so no fairydust, no signature and no layer of packages on a new
# system: root names it for a trial. A system with the Asahi bundle's layer keeps it, on EL with Aurora's own for sound.
# A Mac boots it with boot.sh's boot.bin alone: that kernel wants Aurora's device trees and its own m1n1 (Aura). For
# Touch ID on EL 10 it has packages/'s, which aurora-touchid installs.
# Usage: aurora/bundle.sh <bundle-make> <psboot-install, aarch64> <kernel.sh's directory> <packages/'s, for Touch ID> <out>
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
    esac || { echo "Linux $v: no CONFIG_$o" >&2 && exit 1; }
done
# The Secure Enclave's driver writes to storage macOS shares as soon as it loads. No alias names it, so nothing loads it
# but image/'s aurora-sep, once it is asked to.
[ -n "$(find "$modules/$v" -name 'apple-sep.ko*')" ] && ! grep -q ' apple_sep$' "$modules/$v/modules.alias" ||
    { echo "Linux $v: apple_sep is not a module that only modprobe loads" >&2 && exit 1; }
# By its name rpm-sysext takes the layer for the Asahi bundle's until it has made this one. Without this file it takes the
# layer off, and EL's own Mesa knows no Apple GPU.
packages=run/sysext-packages.d/50-psboot-asahi.toml
mkdir -p "$w/${packages%/*}"
# Aurora's Mesa is the one that fits their driver, and their sound packages need their PipeWire: packages/obs has both.
# Without what links to LLVM, whose version may change under it.
awk 'BEGIN { RS = ""; ORS = "\n\n" }
    /\nreplace = \["mesa-/ { mesa = sub(/"hyperscale-asahi"/, "\"psboot-aurora\"") }
    /\nrepos = \["epel"\]\npackages = .*"asahi-audio"/ {
        sound = sub(/repos = .*/, "repos = [\"epel\", \"psboot-aurora\"]\nreplace = [\"pipewire*\"]\n" \
            "packages = [\"aurora-audio\"]")
    }
    !/speakersafetyd|asahi-audio/
    END { exit !(mesa && sound) }' "$here/../platform/$packages" > "$w/$packages" ||
    { echo "$packages: no Mesa or sound" >&2 && exit 1; }
cat >> "$w/$packages" <<'E'
[repo.psboot-aurora]
baseurl = "https://download.opensuse.org/repositories/home:/psboot:/aurora/EL_10/"
gpgkey = "https://download.opensuse.org/repositories/home:/psboot:/aurora/EL_10/repodata/repomd.xml.key"
includepkgs = "mesa-aurora-filesystem mesa-aurora-dri-drivers mesa-aurora-vulkan-drivers mesa-aurora-va-drivers pipewire* alsa-ucm-conf-aurora aurora-audio speakerguardd-v2* aurora-speaker-upgrade"
priority = "50"
E
# Touch ID, off until it is asked for: its units' conditions as the image has them.
cp -r "$here/image/usr/lib/." "$w/run/"
mkdir -p "$w/run/psboot-kernel/bin"
cp -r "$touchid" "$w/run/psboot-kernel/touchid"
cp "$here/aurora-touchid" "$w/run/psboot-kernel/bin/"
# Theirs, of that kernel's source: it runs a program with 4K pages.
git init -q "$w/linux"
git -C "$w/linux" fetch -q --depth 1 --filter=blob:none https://github.com/aurora-silicon/linux \
    "$(sed -n 's/^commit=//p' "$here/kernel.sh")"
git -C "$w/linux" checkout -q FETCH_HEAD -- tools/aurora-userpages include/uapi/linux/prctl.h
make -s -C "$w/linux/tools/aurora-userpages"
cp "$w/linux/tools/aurora-userpages/userpages" "$w/run/psboot-kernel/bin/"
read -r tag sha < "$here/../rpm-sysext.rev"
curl -sSfL --retry 3 -o "$w/run/psboot-kernel/bin/rpm-sysext" \
    "https://github.com/psboot-dev/rpm-sysext/releases/download/$tag/rpm-sysext-aarch64"
echo "$sha  $w/run/psboot-kernel/bin/rpm-sysext" | sha256sum --quiet -c
chmod 0755 "$w/run/psboot-kernel/bin/rpm-sysext"
PSBOOT_BUNDLE_NATIVE=CONFIG_DRM_AURORA PSBOOT_BUNDLE_ESP=vendorfw/firmware.cpio PSBOOT_BUNDLE_UPDATER=$installer \
    PSBOOT_BUNDLE_RUN=$w/run \
    "$make" "$modules" "$out"
{
    echo "Linux $v: GPL-2.0-only; https://github.com/aurora-silicon/linux/tree/$(sed -n 's/^tag=//p' "$here/kernel.sh"),"
    echo "changed and built by asahi/aurora/kernel.sh in https://github.com/psboot-dev/platforms"
    echo "userpages: GPL-2.0-only; tools/aurora-userpages of that Linux"
    echo "touchid/: GPL-2.0, LGPL-2.1 and MIT, each package names its own; built by asahi/aurora/packages there"
    echo "rpm-sysext $tag: Apache-2.0 OR MIT; https://github.com/psboot-dev/rpm-sysext/tree/$tag"
    echo
    cat "$w/rpms/usr/share/licenses/uboot-aurora/gpl-2.0.txt"
} > "$out/LICENSES"
