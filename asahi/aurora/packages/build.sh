#!/bin/sh
# source.sh's packages, built for EL 10 as the Open Build Service does it: on AlmaLinux 10 with EPEL, and no network but the
# loopback, which tests use.
# Usage: aurora/packages/build.sh <source.sh's directory> <out> <package>...   in the order they need each other
#   <out> has the packages a system installs, and their SELinux modules
# PODMAN= as rpms.sh has it
set -eu
src=$(realpath "$1")
mkdir -p "$2"
out=$(realpath "$2")
shift 2
# --privileged: unshare -n.
${PODMAN:-podman} run --rm --privileged --arch arm64 -v "$src:/src:ro" -v "$out:/out" \
    docker.io/library/almalinux:10 bash -euo pipefail -c '
    dnf -y -q install epel-release dnf-plugins-core >/dev/null
    dnf config-manager --set-enabled crb
    dnf -y -q install cpio iproute redhat-rpm-config rpm-build util-linux >/dev/null
    for p; do
        echo "$p"
        dnf -y builddep "/src/$p/$p.spec" > /tmp/log 2>&1 || { tail -n 20 /tmp/log && exit 1; }
        mkdir /tmp/rpms
        unshare -n sh -c "ip link set lo up && exec \"\$@\"" sh rpmbuild -bb -D "_sourcedir /src/$p" -D "_rpmdir /tmp/rpms" -D "_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" \
            "/src/$p/$p.spec" > /tmp/log 2>&1 || { grep -n -m 20 "error:\|ERROR\|FAILED" /tmp/log; tail -n 200 /tmp/log && exit 1; }
        rm -f /tmp/rpms/*-debug{info,source}-*.rpm
        # For the next: what it is built with, and not all that this needs in a system.
        [ "$p" = "${@: -1}" ] || rpm -U --nodeps --noscripts /tmp/rpms/*.rpm
        rm -f /tmp/rpms/*-{devel,tests}-[0-9]*.rpm
        mv /tmp/rpms/*.rpm /out/ 2>/dev/null || true
        rm -r /tmp/rpms
    done
    mkdir /tmp/x && cd /tmp/x
    for r in /out/*-selinux-*.rpm; do
        [ ! -e "$r" ] || { rpm2cpio "$r" | cpio -idm --quiet && cp usr/share/selinux/packages/targeted/*.pp.bz2 /out/; }
    done
    ls -l /out
' build "$@"
