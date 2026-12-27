#!/bin/bash
# Usage: [ONCE=1] [INSTALLER=<psboot-install>] .github/push-artifact.sh <image> "<tag>..." <file>...
# <file>s, of the directory it runs in, as the artifact <image>:<first tag>; the other tags name its digest. For root's
# podman, logged in.
# ONCE       a first tag that is there stays: another run's of the same commit. Unless these files are a signed kernel
#            bundle, main's, and that one, a branch's, is not.
# INSTALLER  a signed kernel bundle is pulled again and checked as an install checks it
set -euo pipefail

image="$1" signature=SHA256SUMS.sigstore.json there=
read -ra tags <<<"$2"
shift 2
first="$image:${tags[0]}"
# Its sha256 is the artifact's digest.
manifest() { sudo skopeo inspect --raw "docker://$first" 2>/dev/null; }

[ -z "${ONCE:-}" ] || there="$(manifest)" || there=
if [ -z "$there" ] || { [ -e "$signature" ] && ! grep -qF "\"$signature\"" <<<"$there"; }; then
    sudo podman artifact add "$first" "$@"
    sudo podman artifact push "$first"
fi
digest="$(manifest | sha256sum | cut -d' ' -f1)"
if [ -n "${INSTALLER:-}" ] && [ -e "$signature" ]; then
    d="$(mktemp -d)"
    sudo podman artifact rm "$first" >/dev/null 2>&1 || true
    sudo podman artifact pull -q "$first" >/dev/null
    sudo podman artifact extract "$first" "$d"
    # What the files here are signed as.
    sudo "$INSTALLER" signed "$d" "$(sed -n '1s/^# psboot kernel bundle //p' SHA256SUMS)" "$GITHUB_SERVER_URL/$GITHUB_WORKFLOW_REF"
    sudo rm -rf "$d"
fi
for t in "${tags[@]:1}"; do
    sudo skopeo copy -q --retry-times 3 --preserve-digests "docker://$image@sha256:$digest" "docker://$image:$t"
done
