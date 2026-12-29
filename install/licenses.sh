#!/bin/sh
# LICENSES' lines for the crates in a program of this repository: licence and source. The repository's own and psboot's
# are left out: they are Apache-2.0, as said beside them.
# Usage: install/licenses.sh <target> -p <package>... [cargo tree's options]
set -eu
target=$1
shift
crates=$(cargo tree -q --locked --manifest-path "$(dirname "$0")/../Cargo.toml" "$@" -e normal,no-proc-macro \
    --target "$target" --prefix none -f '{p}: {l}')
echo "$crates" | sed 's/ (\*)$//; /^$/d; / (\//d; / (http/d' | LC_ALL=C sort -u | while read -r name v licence; do
    v="${v#v}" && v="${v%:}"
    echo "$name $v: $licence; https://crates.io/crates/$name/$v"
done
