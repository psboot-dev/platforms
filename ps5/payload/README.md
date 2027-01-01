# psboot payload

Installs Linux on a USB drive or on the PS5's M.2 SSD, and starts it with psboot.

- Run it from ps5-payload-manager (`https://platforms.psboot.dev/ps5/payloads.json` as a custom repository). Its page opens in
  the PS5 browser. On a phone or PC it is at `http://<PS5>:8085/`, with the code the PS5's page shows in its address
  and as a QR code; Settings, "Phones and PCs" on the PS5 turns the code off.
- Install Linux goes step by step as psboot's own menu does: one of the images psboot names, or any bootc image by its
  reference, on a USB drive or on the M.2 SSD.
  A USB drive without Linux is erased whole, and Linux starts at once to install on it. On a USB drive with Linux, or on
  the M.2 SSD, the next start of Linux installs; an M.2 SSD without Linux is ERASED, games too, after a countdown. To
  divide the SSD yourself: "Divide it by hand", then "Install from bootc" in psboot's menu on the TV.
- To start Linux, pick "USB drive", with the boot files on it, or "M.2 SSD", with those in `/data/ps5-linux/`, which go
  on in the psboot on the SSD unless that one is older. When it does not come up: "Boot menu of the psboot in
  /data/ps5-linux/" (`psboot.ps5.chained=1`).
- Offline installs: "Only download to it", at the Drive step, stores an image on another USB drive, which the installer
  takes instead of the network
  ([Offline installs](https://github.com/psboot-dev/platforms/blob/main/ps5/README.md#offline-installs)).
- Linux gets the PS5's own Wi-Fi networks. The settings are in `/data/psboot.conf`.

## For developers

The page and its API are on port 8085 on every address; from another address they need the code
(`Authorization: Bearer`), unless `lan_token=0` in `/data/psboot.conf`.

Settings: `image=`, `boot=`, `filesystem=`, `backend=`, `label=` (the M.2 SSD's root), `data_dir=` (under `/data/`),
`usb_data_gib=` (a data partition, exFAT, at the end of a USB drive the installer erases whole; none by default),
`boot_follow=1`, `lan_token=0`.

Starting Linux: the payload finds the boot files (`psboot/uboot-shim` and `EFI/BOOT/BOOTX64.EFI`; on the USB drive or in `data_dir`, as `from` says; without it, the USB drive first), reads them with `cmdline.txt` and
`vram.txt` (both optional; VRAM in hex, a multiple of 16 MiB up to 8 GiB) and sends them after the built-in
ps5-linux-loader on the ELF loader's connection, the loader's stdin (`loader/handoff.patch`). The job lasts until the
loader ends that connection, and fails when the loader reads or prints nothing for five minutes. The installer for a
USB drive without Linux goes the same way, from memory. PS5 OS's Wi-Fi networks reach Linux only in memory, as
`/psboot/connection.json`, with the Bluetooth pairings.

The page is `src/page/`, for the PS5's browser too: a WebKit without `gap` in a flex box, `:focus-visible` or `?.`.
Circle goes back in its history and is an Escape too, so the page goes back itself only when the browser did not. X is
a click where the pointer is, so the page gives it to what the arrows picked while they are used. It asks for no
pointer then, but the browser ignores `cursor: none`. `dryrun=1` in the settings file reaches the installer, which then writes
nothing.

The page names psboot's own list of images (`crates/lib/psboot-images/src/known` there). A name alone (`bazzite`,
`bluefin:lts`) is one of those; anything else is a reference, on ghcr.io unless it names a registry.

The boot files are those `boot=` names (a tag of `ghcr.io/<owner>/psboot-ps5`, or a reference); with none, those the
payload was built with (`PSBOOT_BOOT_FILES`, by their digest: `ps5-payload.yml` names what `latest` is at that time), checked
against that digest as they download. Those in `data_dir` stay: of the psboot there and the one on the M.2 SSD, which
its Linux updates, the newer goes on, and `data_dir`'s `cmdline.txt` counts whole when that is `data_dir`'s. With
`boot_follow=1` the payload replaces them as it starts when they are not those any more (only
without a USB drive with boot files), and the log and the page say from what to what.

A request to the page has at most 64 KiB of body and ten seconds to come in.

An image store on a USB drive is `psboot/images/` (the repository's README, Offline installs, also for the other ways to
fill one): the image, the installer runtime psboot pins and the platform kernel's bundle. PS5 OS does not say whether
the drive is FAT or exFAT, so a file over 4 GiB is refused before anything is downloaded.

Build (Rust nightly, [ps5-rust](https://github.com/neokuze/ps5-rust) pinned by `deps.sh`, ps5-payload-sdk):
`PSBOOT_BOOT_FILES=… ./build.sh` (or `PSBOOT_BOOT_TAG=<tag>`) builds ps5-linux-loader at `loader/upstream`'s commit with
`loader/*.patch`, and the payload with it built in. Its checkout, `deps/ps5-linux-loader` or `PS5_LINUX_LOADER_SRC`, is
build.sh's own: it is reset and cleaned each time.

Test on a Linux host: `./deps.sh && cargo test --features test-hooks` (needs `cpio`, `zstd`, `mke2fs`, `sfdisk`).
