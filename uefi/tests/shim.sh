#!/bin/bash
# uboot-shim in QEMU, started as a kernel with psboot.efi as its initrd, as a board's firmware does.
# Usage: [ARCH=aarch64] uefi/tests/shim.sh <uboot-shim> <psboot.efi> <directory for the logs>
set -euo pipefail
SHIM="$1" EFI="$2" OUT="$3"
# shellcheck source=uefi/tests/lib.sh
. "$(dirname "$0")/lib.sh"

# psboot boots the disk's entry, which has U-Boot's UEFI too.
mkdir -p "$W/root/loader/entries"
cp "$W/linux" "$W/root/vmlinuz"
cp "$W/final.img" "$W/root/"
entry disk > "$W/root/loader/entries/disk.conf"
truncate -s 256M "$W/root.img"
mkfs.ext4 -q -L root -d "$W/root" "$W/root.img"
qemu shim-psboot -kernel "$SHIM" -initrd "$EFI" -append "console=$CON psboot.root=LABEL=root psboot.entry=disk" \
    -drive "file=$W/root.img,format=raw,if=virtio" &
if [ "$arch" = x86_64 ]; then
    # Archives around the psboot.efi, plain and compressed: the shim moves the first behind the rest, and psboot's kernel
    # unpacks both after its own.
    mkdir "$W/more"
    : > "$W/more/more-first"
    # Not padded: psboot.efi is where the archive ends.
    (cd "$W/more" && echo more-first | cpio -o -H newc --quiet -C 4) > "$W/more.cpio"
    cat "$W/more.cpio" "$EFI" > "$W/more.rd"
    truncate -s %4 "$W/more.rd"
    cat "$W/system.zst" >> "$W/more.rd"
    qemu shim-more -kernel "$SHIM" -initrd "$W/more.rd" -append "console=$CON test=more" &
    # A kernel, and its initrd behind it.
    cat "$W/linux" "$W/final.img" > "$W/kernel.rd"
    qemu shim-kernel -kernel "$SHIM" -initrd "$W/kernel.rd" -append "console=$CON test=kernel" &
fi
wait
booted shim-psboot test=disk
by_uboot shim-psboot 2
# From the shim's start, which psboot-stub reads in its RESV.
[ "$arch" != x86_64 ] || grep -aqE 'TEST-INIT-USEC [1-9]' "$OUT/shim-psboot.log" || fail shim-psboot "no LoaderTimeInitUSec"
if [ "$arch" = x86_64 ]; then
    booted shim-more test=more
    grep -aq "TEST-MORE first" "$OUT/shim-more.log" || fail shim-more "not both archives"
    booted shim-kernel test=kernel
    by_uboot shim-kernel 1
fi
echo "uboot-shim ($arch): $(cd "$OUT" && echo shim-*.log)"
