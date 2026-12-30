# uboot-shim

UEFI for a machine whose firmware has none but starts a Linux kernel, or whose BIOS reads an MBR: U-Boot behind a
kernel's header, which starts its initrd, `psboot.efi`. Of the platforms here the PS5 and a BIOS PC need it; a machine
that has UEFI, and U-Boot from elsewhere as a Mac has, does not.

- `src/`, `setup.S`, `shim.ld`: the x86_64 shim. What it hands to psboot-stub and U-Boot is psboot's crate
  `psboot-shim`.
- `../pc/shim`, `../ps5/shim`: a machine's own crate, in this workspace, which the build links with it (`SHIM=`, a PC's
  by default). It may draw psboot's logo (psboot's crate `psboot-logo`) and add a BGRT with the word psboot
  (`uboot_shim::bgrt`), which the next OS's Plymouth shows.
- `u-boot.rev`, `u-boot.patch`, `*_defconfig`, `bootcmd.cmd`, `preboot.cmd`: U-Boot and its configuration. On arm64 it
  has a kernel's header itself, and is the whole `uboot-shim`.
- `build.sh`: `sh uefi/build.sh <out> [x86_64|aarch64]`; the Macs' U-Boot is built by it too, from Asahi's.
- `tests/shim.sh`: boots in QEMU.

## A board

One whose firmware starts a kernel, with `uboot-shim-aarch64` or `uboot-shim-x86_64` from
<https://platforms.psboot.dev/pc/> as the kernel and psboot in one file, `psboot-<arch>.efi` of
`ghcr.io/psboot-dev/psboot`, as its initrd. A Raspberry Pi's `config.txt`, untested:

```
kernel=psboot/uboot-shim
initramfs psboot-aarch64.efi followkernel
```

As `psboot/uboot-shim` on the boot partition it is not updated: `psbootctl update` copies one only from beside the
`psboot.efi` it is given.

## License

U-Boot, which `uboot-shim` holds, is GPL-2.0-or-later (`GPL-2.0.txt`); the shim around it Apache-2.0.
