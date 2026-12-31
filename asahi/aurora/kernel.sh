#!/bin/sh
# Aurora Silicon's kernel for a Mac, by the script that builds the one every distribution packages of theirs, but with
# EL 10's compilers, so that such a system can build modules for it, and with:
# - fs-verity (CONFIG_FS_VERITY). They leave it out, and a kernel without it opens no file of a composefs install.
# - "asahi" for the name of its GPU driver again, not "aurora": a distribution's Mesa goes by that name, Aurora's takes
#   both, and the ABI is Asahi's with additions.
# `uname -r` tells it from theirs by its end, .verity.el10.
# Usage: aurora/kernel.sh <dir>   its usr/lib/modules/<version> in <dir>, with the kernel, its config and device trees
# PODMAN= as rpms.sh has it
# Their release and its commit.
tag=dist-release-7.4.0-aurora29
commit=9a13b0f009c125d7077fddde33f5e1a4610bc32a
set -eu
mkdir -p "$1"
out=$(realpath "$1")
${PODMAN:-podman} run --rm --arch arm64 -e TAG="$tag" -e COMMIT="$commit" -v "$out:/out" \
    quay.io/almalinuxorg/almalinux:10-kitten bash -euo pipefail -c '
    dnf -y -q install epel-release dnf-plugins-core >/dev/null
    dnf config-manager --set-enabled crb
    dnf -y -q install bc bindgen-cli bison cargo clang diffutils dwarves elfutils-devel file findutils flex gcc git kmod lld llvm \
        make openssl openssl-devel perl python3 rsync rust rust-src tar xz zlib-devel zstd >/dev/null
    git clone -q --depth 1 --branch "$TAG" https://github.com/aurora-silicon/linux /src
    cd /src
    [ "$(git rev-parse HEAD)" = "$COMMIT" ] || { echo "$TAG is $(git rev-parse HEAD), not $COMMIT" >&2 && exit 1; }
    echo CONFIG_FS_VERITY=y >> arch/arm64/configs/aurora-dist.config
    sed -i "/name: c\"aurora\"/s/aurora/asahi/" drivers/gpu/drm/asahi/driver.rs
    grep -q "name: c\"asahi\"" drivers/gpu/drm/asahi/driver.rs
    sed -i -e "s/^LV=.*/&.verity.el10/" -e "s/xz -T0 -6/xz -T0 -0/" .github/kernel-dist/build.sh
    pin() { python3 -c "import json; print(json.load(open(\".github/kernel-dist/apfs.json\"))[\"$1\"])"; }
    curl -sSfL --retry 3 -o /tmp/apfs.tar.gz "https://codeload.github.com/aurora-silicon/apfs/tar.gz/$(pin commit)"
    echo "$(pin sha256)  /tmp/apfs.tar.gz" | sha256sum --quiet -c
    mkdir /tmp/apfs && tar -xzf /tmp/apfs.tar.gz -C /tmp/apfs --strip-components=1
    # First what takes a minute.
    make -C /tmp/apfs/kmod engine
    AURORA_REVISION=${TAG##*aurora} .github/kernel-dist/build.sh /tmp/obj /tmp/dist /tmp/apfs
    mkdir /tmp/k && cd /tmp/k
    tar -xf /tmp/dist/kernel-dist-*.tar.xz --strip-components=1 --wildcards "*/Image" "*/config" "*/dtb" "*/lib" "*/toolchain"
    cat toolchain
    m=/out/usr/lib/modules
    mkdir -p "$m" && cp -r lib/modules/* "$m/" && cd "$m"/*
    cp /tmp/k/Image vmlinuz && cp -r /tmp/k/config /tmp/k/dtb .
    # They are in memory as long as the system runs. kmod unpacks them; the signature is of what is in there.
    find . -name "*.ko" -print0 | xargs -0 -n 32 -P "$(nproc)" zstd -q --rm -10
    depmod -b /out/usr "${PWD##*/}"
'
