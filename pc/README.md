# psboot on a BIOS PC

A PC with UEFI needs nothing from here: [psboot's own guide](https://github.com/psboot-dev/psboot/blob/main/docs/install.md).
On one with a BIOS alone, `psboot-bios` writes boot code into the disk's MBR, which starts
[`uboot-shim`](../uefi/README.md) and with it `psboot.efi`, as UEFI would. It takes psboot 0.2.0-pre.4 or newer.

## Install

With `psboot-x86_64.zip` of a [psboot release](https://github.com/psboot-dev/psboot/releases) unpacked in `psboot/`; as
with `grub2-install`, the disk is named:

```sh
curl -sSfLO https://platforms.psboot.dev/pc/psboot-bios
sudo install psboot-bios /usr/local/bin/
sudo psboot-bios install psboot/EFI/BOOT/BOOTX64.EFI /dev/sda # with psboot's package: sudo psboot-bios install /dev/sda
```

`psboot.efi` and its Linux (`psboot/linux-x86_64.efi`) go as one file to `EFI/psboot/psboot.efi` on the disk's ESP, else
in `/boot`, a partition or a directory. The `uboot-shim` in `psboot-bios` goes in the BIOS boot partition of a GPT disk
(1 MiB, type `ef02`), or in the gap before the first partition of an MBR disk, whose first partition is marked active if
none is; what was there is kept in `psboot/boot-sector.old`, and `sudo psboot-bios remove` puts it back. `psbootctl`,
which the install puts in `/usr/local/bin`, does the rest as on any PC (`config`, `once`), but leaves that `psboot.efi`
to `psboot-bios` (`psboot/kept-by`). A plugin, with your `/boot` in place of `/boot/efi` where there is no ESP:
`sudo install -D -m 644 -t /boot/efi/psboot/plugins psboot/psboot/plugins/psboot-x86_64-wifi.psb`

## Updates

```sh
sudo psboot-bios update psboot/EFI/BOOT/BOOTX64.EFI
```

writes a newer `psboot.efi`, the one before as `psboot.efi.old`, and the boot code where the file's blocks changed. A
new `psboot-bios` brings its `uboot-shim` with the next `update` and writes that over the one there: do not cut the power
then, or the PC does not start. Where a package or an image brings `/usr/lib/psboot/psboot.efi`, a service does it at
every start:

```sh
sudo curl -sSfL https://platforms.psboot.dev/pc/psboot-bios-update.service -o /etc/systemd/system/psboot-bios-update.service
sudo systemctl enable psboot-bios-update.service
```

## How it starts

Two ways to `psboot.efi` are tried:

1. The boot code reads the file's blocks through the BIOS, from any controller: FAT, ext4, xfs. On ext4 and xfs the file
   is immutable (`chattr -i` to change it by hand). One that is not the one installed is not started.
2. U-Boot reads it by its path: FAT, ext4, btrfs (on one device), on NVMe, AHCI, IDE, virtio-blk, SD or USB.

So xfs has the first way only and btrfs the second. `psboot-bios install` says which there are, and writes no boot code
when there is none: `/boot` on LVM or RAID (but on a partitioned RAID 1 of whole disks with its metadata at the end),
btrfs behind another controller, a disk with 4096-byte sectors. `sudo psboot-bios` says whether the blocks are still the
file's.

- psboot starts no Windows on a BIOS PC: `psboot-bios remove` brings back what did.
- `/boot` in a btrfs snapshot (openSUSE's root): after a rollback the MBR goes on starting that snapshot's psboot, and
  nothing once it is deleted. Put psboot in a subvolume that has no snapshots: `--esp <directory>` at the install, and
  for the updates `sudo systemctl edit psboot-bios-update.service` with `[Service]` and
  `Environment=SYSTEMD_ESP_PATH=<directory>`.
- Debian's and Ubuntu's `grub-pc` takes the MBR back when it is updated: remove it, or leave the disk unmarked in
  `sudo dpkg-reconfigure grub-pc`.

## A disk image

`psboot-bios image <disk.img> [<kernel arguments>]` writes the boot code for a `psboot.efi` that is `EFI/BOOT/BOOTX64.EFI`
on the image's ESP, so that the image starts on a BIOS too.

## Build

`shim/` is the PC's part of `uboot-shim`, `psboot-bios/` the tool:

```sh
sh uefi/build.sh uboot-shim
UBOOT_SHIM="$PWD/uboot-shim" cargo build --release --target x86_64-unknown-linux-musl -p psboot-bios
pc/tests/bios.sh target/x86_64-unknown-linux-musl/release/psboot-bios <psboot.efi, linux-x86_64.efi beside it> <directory for the logs> # QEMU
```

CI (`pc.yml`) publishes them with `uboot-shim-x86_64`, `uboot-shim-aarch64`, `LICENSES` and `SHA256SUMS` at
`https://platforms.psboot.dev/pc/`.
