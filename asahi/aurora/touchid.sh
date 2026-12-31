#!/bin/sh
# Aurora Silicon's Touch ID packages for EL 10, which they have for Fedora alone: built by their recipes, at rpms.rev's
# release. bundle.sh carries them, and aurora-touchid puts them in a system.
# Usage: aurora/touchid.sh <dir>   the packages and their SELinux modules in <dir>
# PODMAN= as rpms.sh has it
# The commit of rpms.rev's release; the recipes have the sources' sha256.
recipe=28d033b88875e582067f8bf09f16a51b81891610
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
out=$(realpath "$1")
release=$(sed -n 's|.*/releases/download/\([^/]*\)/libfprint-[0-9].*|\1|p' "$here/rpms.rev")
${PODMAN:-podman} run --rm --arch arm64 -e TAG="$release" -e RECIPE="$recipe" -v "$out:/out" \
    quay.io/almalinuxorg/almalinux:10-kitten bash -euo pipefail -c '
    dnf -y -q install epel-release dnf-plugins-core >/dev/null
    dnf config-manager --set-enabled crb
    dnf -y -q install cpio git python3 redhat-rpm-config rpm-build >/dev/null
    git clone -q --depth 1 --branch "$TAG" https://github.com/aurora-silicon/fedora-aurora /src
    cd /src
    [ "$(git rev-parse HEAD)" = "$RECIPE" ] || { echo "$TAG is $(git rev-parse HEAD), not $RECIPE" >&2 && exit 1; }
    # Their script takes Fedora 44 and 45 only.
    echo "%fedora 45" > /etc/rpm/macros.fedora
    # EL 10 has neither, and only tests the recipe does not run use them.
    sed -i -E "/^BuildRequires:.*python3-(dbusmock|libpamtest)$/d" packages/fprintd/fprintd.spec
    # What this interface of a newer policy does.
    sed -i "s/^auth_nnp_domtrans_chkpwd(\(.*\))$/allow \1 chkpwd_t:process2 nnp_transition;/" packages/aurora-sep/aurora_sep.te
    for p in libfprint fprintd aurora-touchid-rearm aurora-xart aurora-sep-host-state aurora-sep; do
        echo "$p"
        # It is built against fprintd, which EL 10 does not have.
        [ "$p" != aurora-sep ] ||
            dnf -y -q install out/rpms/libfprint{,-devel,-selinux}-[0-9]*.rpm out/rpms/fprintd-[0-9]*.rpm >/dev/null
        AURORA_INSTALL_BUILDDEPS=1 scripts/build-rpm "$p" > /tmp/log 2>&1 || { tail -n 200 /tmp/log && exit 1; }
    done
    for p in libfprint libfprint-selinux fprintd fprintd-pam aurora-touchid-rearm aurora-xart aurora-sep-host-state \
        aurora-sep aurora-sep-selinux; do cp "out/rpms/$p"-[0-9]*.rpm /out/; done
    mkdir /tmp/x && cd /tmp/x
    for r in /out/*-selinux-*.rpm; do rpm2cpio "$r" | cpio -idm --quiet; done
    cp usr/share/selinux/packages/targeted/*.pp.bz2 /out/
    ls -l /out
'
