#!/bin/bash
# Source packages for EL 10 of what Aurora Silicon has for Fedora alone, by their recipes at rpms.rev's release: their
# Mesa, with the two it is built with that EL 10 lacks, and Touch ID's. Each is a directory in <dir>, with all its
# sources, for a build without network: build.sh's, and the Open Build Service's (obs/).
# Usage: aurora/packages/source.sh <dir>   Needs git, curl, python3.
set -euo pipefail
# The commit of rpms.rev's release; the recipes have the sources' sha256.
recipe=28d033b88875e582067f8bf09f16a51b81891610
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
out=$(realpath "$1")
w=$(mktemp -d)
trap 'rm -rf "$w"' EXIT
release=$(sed -n 's|.*/releases/download/\([^/]*\)/libfprint-[0-9].*|\1|p' "$here/../rpms.rev")
git -c advice.detachedHead=false clone -q --depth 1 --branch "$release" https://github.com/aurora-silicon/fedora-aurora "$w/src"
commit=$(git -C "$w/src" rev-parse HEAD)
[ "$commit" = "$recipe" ] || { echo "$release is $commit, not $recipe" >&2 && exit 1; }
theirs=(mesa-aurora libfprint fprintd aurora-touchid-rearm aurora-xart aurora-sep-host-state aurora-sep)
for p in "${theirs[@]}"; do
    mkdir "$out/$p"
    find "$w/src/packages/$p" -maxdepth 1 -type f -exec cp -t "$out/$p" {} +
    [ ! -d "$w/src/packages/$p/f45" ] || cp "$w/src/packages/$p/f45"/* "$out/$p/"
done
for p in spirv-llvm-translator wayland-protocols; do
    mkdir "$out/$p"
    cp "$here/$p.spec" "$out/$p/"
done
# EL 10 has none of these. Without umockdev libfprint's tests leave out the replays of USB readers; only tests fprintd's
# recipe does not run use the others.
sed -i -E '/^BuildRequires:.*(umockdev >= .*|python3-(dbusmock|libpamtest))$/d' "$out"/{libfprint,fprintd}/*.spec
# For the service, which installs for a build without asking all of it: libfprint requires fprintd, which is built with
# it, and docbook-utils one of several browsers.
sed -i '1i #!BuildIgnore: fprintd(aurora-no-enroll-gc) text-www-browser' "$out"/{libfprint,fprintd}/*.spec
# It numbers the releases itself.
sed -i 's/(aurora-sep-selinux >= 1-22 if /(aurora-sep-selinux if /' "$out/aurora-touchid-rearm/aurora-touchid-rearm.spec"
# And it does not choose between EL's Mesa, which libglvnd and libva require, and this one.
sed -i '0,/^BuildRequires:/s//BuildRequires: mesa-filesystem mesa-libEGL mesa-libGL\n&/' "$out/mesa-aurora/mesa-aurora.spec"
# Without AMD's newer GPUs, which only a PC or an external enclosure has: they want a newer libdrm than EL 10's.
sed -i -e '/-Dvulkan-drivers=/s/,radeonsi,/,/' -e '/-Dvulkan-drivers=/s/,amd,/,/' -e 's/^for icd in radeon /for icd in /' \
    -e '/^grep .*radeonsi_drv_video/d' "$out/mesa-aurora/mesa-aurora.spec"
# A stress test of its buffer cache also asserts that some buffer sat there aged, which is up to the scheduler.
sed -i 's|^%autosetup .*|&\nsed -i "/assert(p_atomic_read(\&mock.dontneed_calls) > 0);/d" src/aurora/lib/tests/test-agx-bo-cache-locks.c|' \
    "$out/mesa-aurora/mesa-aurora.spec"
# What this interface of a newer policy does.
sed -i 's/^auth_nnp_domtrans_chkpwd(\(.*\))$/allow \1 chkpwd_t:process2 nnp_transition;/' "$out/aurora-sep/aurora_sep.te"

# <package> <file> <sha256> <address>
{
    cat <<'E2'
spirv-llvm-translator spirv-llvm-translator-22.1.10.tar.gz a010c2bc004dbdc7de1adea1b45016bcacd58f4d00f29491ac63816ee95cbc2a https://github.com/KhronosGroup/SPIRV-LLVM-Translator/archive/v22.1.10.tar.gz
spirv-llvm-translator spirv-headers-5c6004e758e0c80185ef2cee93ae5c10fa342a5b.tar.gz cc1bdb9d3ecee75c00eab4e60387909d27152ec5f13ac928ee984ae952b6f70c https://github.com/KhronosGroup/SPIRV-Headers/archive/5c6004e758e0c80185ef2cee93ae5c10fa342a5b.tar.gz
wayland-protocols wayland-protocols-1.50.tar.xz 4460c20cfcf68b994a5ee206ed15fc19ad312f16c96075186e83b0e3f4aa48a5 https://gitlab.freedesktop.org/wayland/wayland-protocols/-/releases/1.50/downloads/wayland-protocols-1.50.tar.xz
E2
    python3 - "$w/src" "${theirs[@]}" <<'E2'
import sys
from pathlib import Path
sys.path.insert(0, sys.argv[1] + "/scripts")
import fedoralib
recipes = fedoralib.sources(Path(sys.argv[1]), 45)
for p in sys.argv[2:]:
    if p in recipes:
        r = recipes[p]
        for s in [r, *r.get("extra_sources", {}).values()]:
            file, url = s.get("archive_file", f"{p}-{s['commit']}.tar.gz"), s["source_url"]
            # GitLab packs an archive anew, and not always to the same bytes: Aurora's copy.
            if "gitlab" in url and "/archive" in url:
                url = f"https://github.com/aurora-silicon/fedora-aurora/releases/download/source-cache/{file}"
            print(p, file, s["sha256"], url)
E2
} > "$w/sources"
# The service gets them by sources.spec, which is only their addresses (its download_files reads every spec file, and it
# builds the one with the package's name). %prep checks them there too.
while read -r p file sha url; do
    d=$out/$p
    curl -sSfL --retry 3 -o "$d/$file" "$url"
    echo "$sha  $file" >> "$d/sources.sha256"
    (cd "$d" && tail -n 1 sources.sha256 | sha256sum --quiet -c)
    [ -e "$d/sources.spec" ] || printf 'Name: sources\nVersion: 0\nRelease: 0\nSummary: Sources\nLicense: MIT\n' > "$d/sources.spec"
    echo "Source$(grep -c ^Source "$d/sources.spec"): $url#/$file" >> "$d/sources.spec"
done < "$w/sources"
for f in "$out"/*/sources.sha256; do
    d=${f%/*}
    sed -i -e '0,/^Source0:/s//Source9000: sources.sha256\n&/' \
        -e 's/^%prep$/&\n(cd %{_sourcedir} \&\& sha256sum --quiet -c %{SOURCE9000})/' "$d/${d##*/}.spec"
    grep -q '^(cd %{_sourcedir}' "$d/${d##*/}.spec"
done
