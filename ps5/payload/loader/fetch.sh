#!/bin/bash
# ps5-linux-loader in $1 at LOADER_REF (loader/upstream), with loader/*.patch committed on top, so that its
# `git archive HEAD` is the source that is built. $1 is a checkout for this alone: what is not committed in it goes.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
. "$here/upstream"
dir="$1"
[ -e "$dir" ] || git clone -q "https://github.com/$UPSTREAM" "$dir"
[ -e "$dir/.git" ] || { echo "$dir is not a git checkout" >&2; exit 1; }
git -C "$dir" cat-file -e "$LOADER_REF^{commit}" 2>/dev/null ||
    git -C "$dir" fetch -q "https://github.com/$UPSTREAM" "$LOADER_REF"
git -C "$dir" -c advice.detachedHead=false checkout -q -f "$LOADER_REF"
git -C "$dir" clean -q -fdx
for p in "$here"/*.patch; do
    git -C "$dir" apply --index "$p"
    git -C "$dir" -c user.name=psboot -c user.email=psboot@users.noreply.github.com \
        commit -q -m "psboot: $(basename "$p" .patch)"
done
