#!/bin/sh
# rpms.rev's kernel-aurora, built again by its own recipe with fs-verity (CONFIG_FS_VERITY). Aurora leaves that out, and
# a kernel without it opens no file of a composefs install. And its GPU driver says it is "asahi" again, not "aurora": a
# distribution's Mesa goes by that name, Aurora's takes both, and the ABI is Asahi's with additions. `uname -r` tells it
# from Aurora's by its end, .verity.
# Usage: aurora/kernel.sh <dir>   the files of its kernel-aurora-core and kernel-aurora-modules-extra in <dir>
# FEDORA=, PODMAN= as rpms.sh has them
# The recipe's commit, of the release rpms.rev's kernel is in; the recipe has the sources' sha256.
recipe=211c67d6069c660f55c4849e7a98d963f0f16f7d
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
out=$(realpath "$1")
release=$(sed -n 's|.*/releases/download/\([^/]*\)/kernel-aurora-core-.*|\1|p' "$here/rpms.rev")
${PODMAN:-podman} run --rm --arch arm64 -e TAG="$release" -e RECIPE="$recipe" -e AURORA_FEDORA_RELEASE="${FEDORA:-45}" \
    -v "$out:/out" "quay.io/fedora/fedora:${FEDORA:-45}" bash -euo pipefail -c '
    dnf -y -q --setopt=minrate=100k install cpio dnf5-plugins git python3 rpm-build >/dev/null
    git clone -q --depth 1 --branch "$TAG" https://github.com/aurora-silicon/fedora-aurora /src
    cd /src
    [ "$(git rev-parse HEAD)" = "$RECIPE" ] || { echo "$TAG is $(git rev-parse HEAD), not $RECIPE" >&2 && exit 1; }
    echo CONFIG_FS_VERITY=y >> packages/kernel-aurora/fedora.config
    driver=drivers/gpu/drm/asahi/driver.rs
    sed -i -e "s/^Release: .*/&.verity/" \
        -e "/^%autosetup/a sed -i /name:.c.aurora/s/aurora/asahi/ $driver\ngrep -q name:.c.asahi $driver" \
        packages/kernel-aurora/kernel-aurora.spec
    AURORA_INSTALL_BUILDDEPS=1 scripts/build-rpm kernel-aurora
    cd /out
    for p in core modules-extra; do rpm2cpio /src/out/rpms/kernel-aurora-$p-[0-9]*.rpm | cpio -idm --quiet; done
'
