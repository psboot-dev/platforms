#!/bin/sh
# Aurora Silicon's Mesa for EL 10, which they have for Fedora alone: built by its recipe, at touchid.sh's release.
# Usage: aurora/mesa.sh <dir>   the packages in <dir>
# PODMAN= as rpms.sh has it
# What EL 10 lacks: the SPIR-V translator, the one of https://gitlab.com/CentOS/Hyperscale/rpms/mesa, and
# wayland-protocols of their Mesa's own version, by its subprojects/wayland-protocols.wrap.
translator=e65dde28ce8f12ef7245914fa2850260328669e4
protocols="1.50 4460c20cfcf68b994a5ee206ed15fc19ad312f16c96075186e83b0e3f4aa48a5"
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
out=$(realpath "$1")
recipe=$(sed -n 's/^recipe=//p' "$here/touchid.sh")
${PODMAN:-podman} run --rm --arch arm64 -e RECIPE="$recipe" -e TRANSLATOR="$translator" -e PROTOCOLS="$protocols" -v "$out:/out" \
    docker.io/library/almalinux:10 bash -euo pipefail -c '
    dnf -y -q install epel-release dnf-plugins-core >/dev/null
    dnf config-manager --set-enabled crb
    dnf -y -q install cmake gcc-c++ git llvm-devel llvm-static ninja-build python3 redhat-rpm-config rpm-build \
        spirv-headers-devel spirv-tools-devel zlib-devel >/dev/null
    at() { git init -q "$3" && git -C "$3" fetch -q --depth 1 "https://github.com/$1" "$2" && git -C "$3" checkout -q FETCH_HEAD; }
    at aurora-silicon/fedora-aurora "$RECIPE" /src
    llvm=$(rpm -q --qf "%{VERSION}" llvm-devel)
    echo "LLVM $llvm, $(cat /etc/almalinux-release), $(rpm -q rust meson libdrm wayland-devel spirv-headers-devel spirv-tools-devel | xargs)"
    TRANSLATOR=refs/heads/llvm_release_${llvm%%.*}0
    at KhronosGroup/SPIRV-LLVM-Translator "$TRANSLATOR" /translator
    cd /src
    # Their script takes Fedora 44 and 45 only.
    echo "%fedora 45" > /etc/rpm/macros.fedora
    sed -i "/^BuildRequires:/s/ spirv-llvm-translator-devel//" packages/mesa-aurora/f45/mesa-aurora.spec
    dnf builddep -y -q packages/mesa-aurora/f45/mesa-aurora.spec >/dev/null
    cmake -G Ninja -S /translator -B /tmp/t -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr -DLLVM_LIBDIR_SUFFIX=64 \
        -DBUILD_SHARED_LIBS=ON -DLLVM_EXTERNAL_SPIRV_HEADERS_SOURCE_DIR=/usr/include/spirv/ > /tmp/log 2>&1 &&
        ninja -C /tmp/t install >> /tmp/log 2>&1 || { tail -n 100 /tmp/log && exit 1; }
    ldconfig
    read -r v sha <<< "$PROTOCOLS"
    curl -sSfL --retry 3 -o /tmp/p.tar.xz \
        "https://gitlab.freedesktop.org/wayland/wayland-protocols/-/releases/$v/downloads/wayland-protocols-$v.tar.xz"
    echo "$sha  /tmp/p.tar.xz" | sha256sum --quiet -c
    tar -xf /tmp/p.tar.xz -C /tmp
    meson setup --prefix=/usr -Dtests=false /tmp/p "/tmp/wayland-protocols-$v" >/dev/null
    meson install -C /tmp/p >/dev/null
    scripts/build-rpm mesa-aurora > /tmp/log 2>&1 || { grep -n -m 20 "error:\|ERROR\|FAILED" /tmp/log; tail -n 200 /tmp/log && exit 1; }
    for p in filesystem dri-drivers vulkan-drivers; do cp "out/rpms/mesa-aurora-$p"-[0-9]*.rpm /out/; done
    ls -l /out
'
