#!/bin/bash
# psboot-bios's disks in QEMU, started by SeaBIOS: an image, and disks installed on from a running Linux.
# Usage: pc/tests/bios.sh <psboot-bios> <psboot.efi, linux-x86_64.efi beside it> <directory for the logs>
set -euo pipefail
BIOS="$1" EFI="$2" OUT="$3"
LINUX_EFI="$(dirname "$EFI")/linux-x86_64.efi"
HERE="$(dirname "$0")"
# shellcheck source=uefi/tests/lib.sh
. "$HERE/../../uefi/tests/lib.sh"
ESP=C12A7328-F81F-11D2-BA4B-00A0C93EC93B LINUX=0FC63DAF-8483-4772-8E79-3D69D8477DE4
BIOS_BOOT=21686148-6449-6E6F-744E-656564454649

# <name>.img with <name>.part at 2 MiB, after a BIOS boot partition; without a type an MBR disk.
disk() { # <name> [<the partition's type>]
    truncate -s 324M "$W/$1.img"
    if [ -n "${2:-}" ]; then
        printf 'label: gpt\nstart=2048, size=2048, type=%s\nstart=4096, size=655360, type=%s\n' "$BIOS_BOOT" "$2"
    else
        printf 'label: dos\nstart=4096, size=655360, type=83\n'
    fi | sfdisk -q "$W/$1.img"
    dd if="$W/$1.part" of="$W/$1.img" bs=2M seek=1 conv=notrunc,sparse status=none
}

# An image with psboot as EFI/BOOT/BOOTX64.EFI on its ESP, from an NVMe disk.
image() {
    truncate -s 320M "$W/image.part"
    mkfs.vfat -F 32 "$W/image.part" > /dev/null
    entry image > "$W/image.conf"
    mmd -i "$W/image.part" ::/EFI ::/EFI/BOOT ::/loader ::/loader/entries ::/psboot
    mcopy -i "$W/image.part" "$EFI" ::/EFI/BOOT/BOOTX64.EFI
    mcopy -i "$W/image.part" "$LINUX_EFI" ::/psboot/
    mcopy -i "$W/image.part" "$W/linux" ::/vmlinuz
    mcopy -i "$W/image.part" "$W/final.img" ::/final.img
    mcopy -i "$W/image.part" "$W/image.conf" ::/loader/entries/
    disk image "$ESP"
    "$BIOS" image "$W/image.img" "console=$CON psboot.menu=0"
    qemu bios-image -device "nvme,drive=d,serial=psboot" -drive "file=$W/image.img,format=raw,if=none,id=d"
}

image &
mkdir -p "$W/tree/root/boot" "$W/install/usr/bin" "$W/install/files"
for n in esp xfs btrfs ext4; do truncate -s 320M "$W/$n.part"; done
{
    mkfs.vfat -F 32 "$W/esp.part"
    mkfs.xfs -q "$W/xfs.part"
    mkfs.btrfs -q --rootdir "$W/tree" --subvol default:root "$W/btrfs.part"
    mkfs.ext4 -q "$W/ext4.part"
} > /dev/null
disk esp "$ESP"
disk xfs "$LINUX"
disk btrfs "$LINUX"
disk ext4
cp "$HERE/init" "$W/install/init"
cp "$BIOS" "$W/install/usr/bin/psboot-bios"
cp "$EFI" "$W/install/files/psboot.efi"
cp "$LINUX_EFI" "$W/install/files/"
cp "$W/linux" "$W/install/files/vmlinuz"
cp "$W/final.img" "$W/install/files/"
chmod 755 "$W/install/init" "$W/install/usr/bin/psboot-bios"
archive "$W/install" "$W/install.zst"
cat "$W/initrd" "$W/install.zst" > "$W/install.img"
drives=()
for n in esp xfs btrfs ext4; do drives+=(-drive "file=$W/$n.img,format=raw,if=virtio"); done
qemu bios-installs -smp 2 "${drives[@]}" -kernel "$W/linux" -initrd "$W/install.img" -append "console=$CON"
booted bios-installs installed

# The first of psboot.efi's blocks in the boot code after the MBR (setup.S, extents); 1 MiB into them.
at=$(od -An -tu8 -j $((512 + 4 * 512)) -N8 "$W/ext4.img")
head -c 4096 /dev/urandom | dd of="$W/ext4.img" bs=512 seek=$((at + 2048)) conv=notrunc status=none
[ "$(od -An -tu1 -j 446 -N1 "$W/ext4.img")" -eq 128 ] || fail bios-installs "ext4: no partition marked active"
# What some BIOSes do to the MBR they read, where a FAT's parameters would be.
head -c 87 /dev/urandom | dd of="$W/esp.img" bs=1 seek=3 conv=notrunc status=none
for n in esp xfs btrfs ext4; do
    case $n in
        esp) dev=(-M q35 -device "ide-hd,drive=d") ;;
        xfs) dev=(-vga none -device virtio-scsi-pci -device "scsi-hd,drive=d") ;;
        btrfs) dev=(-device "nvme,drive=d,serial=psboot") ;;
        # RAM above 4 GiB: SeaBIOS puts another NVMe disk's BAR at the top of the CPU's addresses.
        ext4) dev=(-M q35 -m 3072 -device "ide-hd,drive=d" -device "nvme,drive=n,serial=other"
            -drive "if=none,id=n,format=raw,file=null-co://,file.read-zeroes=on") ;;
    esac
    qemu "bios-$n" "${dev[@]}" -drive "file=$W/$n.img,format=raw,if=none,id=d" &
done
wait
booted bios-image test=image
by_uboot bios-image 2
for n in esp xfs btrfs ext4; do
    booted "bios-$n" "test=$n .*test.config=1"
    by=blocks want=blocks
    ! grep -aq "Booting: Label: psboot Device path" "$OUT/bios-$n.log" || by=U-Boot
    [ $n = esp ] || [ $n = xfs ] || want=U-Boot
    [ $by = $want ] || fail "bios-$n" "psboot.efi by $by, not by $want"
    echo "bios-$n: psboot.efi by $by, then the disk's entry"
done
