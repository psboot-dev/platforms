#!/bin/bash
# Usage: kernel/headers.sh <site> <new>
# The Open Build Service has only its newest build. <site>/<tag>/ is a repository of the headers packages of the kernels
# in the bundles <tag>, this one's (<new>/headers-<tag>/*.rpm) and the four before it; <site>/obs.asc signed them.
set -euo pipefail

mkdir -p "$1"
cp "$(dirname "$0")/obs.asc" "$1/"
for new in "$2"/headers-*; do
    d="$1/${new##*/headers-}"
    mkdir -p "$d"
    cp "$new"/*.rpm "$d/"
    # shortcut: by count, more once a channel stays on an older kernel than that.
    find "$d" -name '*.rpm' | sort -V | head -n -5 | xargs -r rm
    createrepo_c -q "$d"
done
find "$1" -name '*.rpm' | sort
