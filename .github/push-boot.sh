#!/bin/bash
# Usage: sudo .github/push-boot.sh <out> <image> "<tag>..."
# What ps5.yml publishes under each <tag>, from <out>: the boot files as <image>:<tag>, and the platform kernels' bundles,
# which ps5-install kernel takes (latest by default), as <image>-platform:<tag> and :<tag>-ogc.
set -euo pipefail

push="$(realpath "$(dirname "$0")")/push-artifact.sh"
cd "$1"
image="$2"
read -ra tags <<<"$3"
"$push" "$image" "${tags[*]}" bzImage initrd.img install.img uboot-shim psboot.efi \
    psboot-ps5 ps5-install psbootctl ps5-modprobe.conf LICENSES
for b in '' -ogc; do
    (cd "platform$b" && "$push" "$image-platform" "${tags[*]/%/$b}" *)
done
