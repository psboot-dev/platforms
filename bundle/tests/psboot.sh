#!/bin/bash
# psboot's own psboot.efi with another program in it: the pinned artifact's kernel, initramfs and stub, and a psboot that
# has the bundle's plugin (asahi/crates/psboot-asahi).
# Usage: bundle/tests/psboot.sh <arch> <psboot's artifact's files> <psboot, static> <out.efi>
# Needs cpio, zstd and objcopy.
set -euo pipefail
a=$1 p=$(realpath "$2")
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
mkdir "$t/bin"
install -m 755 "$3" "$t/bin/psboot"
cp "$p/psboot-$a.initrd" "$t/initrd"
(cd "$t" && echo bin/psboot | cpio -o -H newc -R 0:0 --quiet | zstd -q) >> "$t/initrd"
set -- "$4"
for s in osrel psbver cmdline uname sbat; do
    objcopy -O binary --only-section=".$s" "$p/psboot-$a.efi" "$t/raw"
    tr -d '\0' < "$t/raw" > "$t/$s"
    [ -s "$t/$s" ] || { echo "$p/psboot-$a.efi: no .$s" >&2 && exit 1; }
    set -- "$@" ".$s:@$t/$s"
done
objcopy -O binary --only-section=.psbctl "$p/psboot-$a.efi" "$t/psbctl"
"$p/psboot-build-$a" uki "$p/psboot-stub-$a.efi" "$@" ".initrd:@$t/initrd" ".linux:@$p/psboot-$a.linux" ".psbctl:@$t/psbctl"
