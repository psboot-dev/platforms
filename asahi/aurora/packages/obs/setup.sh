#!/bin/bash
# The project on the Open Build Service that builds source.sh's packages from the branch obs-aurora, and signs them. Run
# again, it brings the project up to this file. Needs osc, signed in.
# Usage: aurora/packages/obs/setup.sh [project]
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
PROJECT="${1:-home:psboot:aurora}"

# Who is in it stays.
people="$(osc meta prj "$PROJECT" 2>/dev/null | grep -E '<(person|group) ' || true)"
[ -n "$people" ] || people="<person userid=\"$(osc whois | cut -d: -f1)\" role=\"maintainer\"/>"
# rebuild: only for new sources, not for each new compiler.
osc meta prj "$PROJECT" -F - <<E2
<project name="$PROJECT">
  <title>psboot: Aurora Silicon's Mesa, Touch ID and speakers for EL 10</title>
  <description>https://github.com/psboot-dev/platforms, asahi/aurora/packages</description>
  $people
  <repository name="EL_10" rebuild="local">
    <path project="Fedora:EPEL:10" repository="standard"/>
    <path project="AlmaLinux:10" repository="standard"/>
    <arch>aarch64</arch>
  </repository>
</project>
E2
for package in spirv-llvm-translator wayland-protocols mesa-aurora \
    libfprint fprintd aurora-touchid-rearm aurora-xart aurora-sep-host-state aurora-sep \
    libldac pipewire alsa-ucm-conf-aurora aurora-audio speakerguardd-v2 aurora-speaker-upgrade; do
    osc meta pkg "$PROJECT" "$package" -F - <<E2
<package name="$package" project="$PROJECT"><title>$package</title><description/></package>
E2
    [ "$package" != mesa-aurora ] ||
        osc api -X PUT -T "$HERE/_constraints" "/source/$PROJECT/$package/_constraints"
    osc api -X PUT -d "$(sed "s/@PACKAGE@/$package/" "$HERE/_service")" "/source/$PROJECT/$package/_service"
done
echo "https://build.opensuse.org/project/show/$PROJECT"
