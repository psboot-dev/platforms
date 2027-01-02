# psboot-ps5

[psboot](https://github.com/psboot-dev/psboot) on the PlayStation 5: its plugins for the PS5, the shim that
lights the TV before U-Boot, its kernel, stage-1, the initramfs the PS5 loader starts with that kernel, the
installer and the payload that starts it all. It installs any bootc image; one without a PS5 kernel boots on the
platform kernel below.

| Path | |
|---|---|
| `crates/psboot-ps5` | psboot with the PS5's plugins (`/bin/psboot` in stage-1), and `psboot-ps5 load` and `blessed` in the OS |
| `crates/ps5-platform` | what stage-1, an installer and a payload agree on: the M.2 SSD's GPT, roots, `cmdline.txt` |
| `crates/ps5-install` | the installer: psboot's psboot-install (the runtime that makes every root, stage-1's `auto`, image stores and `store`) with the PS5's targets, the M.2 SSD's partitions and a USB drive's (a blank one's by its size), and its boot files |
| `shim/` | the PS5's part of [`uefi/`](../uefi/README.md)'s uboot-shim: display, EDID and modes; it draws psboot's boot logo and adds uboot-shim's BGRT, the word psboot |
| `kernel/` | the PS5 kernel source (`source.sh`: Linux, ps5-linux-patches and ps5-linux-image at the `*.rev` pins, as the onboard Wi-Fi's driver is, with `kernel/patches` in the order of `patches/series`), which an image's own PS5 kernel can start from too; psboot's kernel is it with `kernel/psboot.config` |
| `payload/` | the psboot payload: a web UI in the PS5 browser that installs and starts Linux with ps5-linux-loader (`ps5-payload.yml`: Pages, a ps5-payload-manager repository) |
| `stage1/` | stage-1: `build.sh`, and the kernel modules it loads (`modules`, `modules.bt`, `modules.net`, `modules.partition`, `modules.installer`) |
| `kernel/packages/` | the platform kernels as packages of Debian, Ubuntu, Arch, Fedora and EL (Packages, below) |
| `platform/` | what the platform kernel's bundle gives an OS: kernel arguments (`cmdline`) and files for `/run` (`run/`: units, udev rules) |
| `tests/` | CI's tests: stage-1 with a stub kexec, what the installer carries, a stock image on the platform kernel's bundle, the kernel's M.2 patch in QEMU, and the kernel packages built in their distributions |

## Build

```sh
sudo kernel/build.sh work/kmod
sudo stage1/build.sh out/initrd.img work/kmod/lib/modules/<version>   # or none
```

CI (`ps5.yml`) publishes them as `ghcr.io/<owner>/psboot-ps5` (`latest`, `pre`, the commit, `pr-<n>` with its head commit;
a pull request writes neither `latest` nor the tag of a commit on `main`, nor the kernel `main` reuses):
`install.img` (the installer after stage-1), `uboot-shim`, `psboot.efi` (a UKI of psboot's kernel and stage-1),
`psboot-ps5`, `ps5-install`, `psbootctl`, `ps5-modprobe.conf` (the module options the PS5 needs, as stage-1 loads them)
and `LICENSES`.
`psboot.efi` is a shell script too, which puts `psbootctl` in `/usr/local/bin` and runs it: on a PS5's Linux
`sudo sh /boot/EFI/BOOT/BOOTX64.EFI` (`/boot/efi/…` on ostree) says which psboot is on the ESP.

An image with a PS5 kernel of its own has `psboot.efi` and `uboot-shim` in `/usr/lib/psboot/`, `psboot-ps5` in
`/usr/libexec/ps5/`, `ps5-install` in `/usr/bin/`, the units and udev rules of `platform/run/` with these paths and,
from psboot's package, `psbootctl` and its units. The installer writes the boot files from there, and
psboot-update.service, which takes `/usr/lib/psboot/psboot.efi`, puts a newer one on the ESP of the OS's disk (a USB
drive's FAT) at every boot, never an older one, as systemd-boot-update.service does (`sudo systemctl mask psboot-update`
stops that). A warm reboot (`psboot-ps5 load`)
starts the uboot-shim and `psboot.efi` on that FAT with its `cmdline.txt`, as a cold boot does, not the next
deployment's: a new deployment's newer psboot gets onto the FAT at the deployment's first boot and runs from the
warm reboot after it. `ps5-install` leaves a `cmdline.txt` on every FAT it writes the boot files to, with the
default arguments (`console=tty0 idle=halt preempt=full`) when there was none.
Without a `cmdline.txt` on the FAT, the default arguments and `psboot.root=` from the kernel's `root=` take its place.
When the FAT has no psboot, or one older than the running system's and no `cmdline.txt`, a warm reboot starts the next
deployment's psboot (the running one's when the next ships none) with that `psboot.root=`; `reboot psboot-shim` still
takes the FAT's.
A warm reboot names that FAT in `psboot.ps5.started_from=UUID=`.
A new deployment's boots are counted when its image, or its kernel bundle, has psboot-bless.service: `psboot-ps5 load` gives its entry
tries, `psbootctl health` runs `/usr/lib/psboot/health.d` and `/etc/psboot/health.d` before boot-complete.target,
`psbootctl bless good` takes the counter off after it, and `psboot-ps5 blessed` (psboot-ps5-blessed.service) notes the
deployment, which gets no tries again.
The tries are `psboot.ps5.boot_tries=N` (3 without it; 0 turns counting off) from the running OS's own command
line, its entry's arguments, else `/etc/kernel/tries`; `cmdline.txt` does not set them. `psboot.ps5.rollback=1` on
the kernel's command line (the payload's "Previous version") boots the deployment bootc would roll back to,
for that boot only; without one, or when it failed, the menu waits. `psboot.ps5.keep_display=N` (psboot's command
line, else the entry's, 1 without either) is what stage-1's amdgpu gets as `keep_display` before the kexec: 1 leaves
the picture on for the next kernel. amdgpu loads with no menu too, while the root is looked for; not after a warm
reboot, which passes `psboot.ps5.gpu_on=1`. An option written `=1` here is on with `yes`, `true` or `on` as well.

Each disk's ESP has its own OS's psboot. Started from `/data` (`psboot.ps5.started_from=none`, which the payload
passes), psboot hands over before the menu, as soon as the root is found, to the psboot on that root's disk's ESP: its
uboot-shim and psboot with its `cmdline.txt`, and over that the `psboot.*` options this one was started with. The
psboot in `/data` goes on itself where there is none, where that one is older than itself (`psbootctl update`'s order)
or not the PS5's, where it does not load, and under `psboot.ps5.chained=1`
(in `/data`'s `cmdline.txt`: the way in when the one on the ESP does not come up).

When the entry picked is on a disk whose ESP has psboot's boot files, and that ESP is not the FAT psboot was started
from (the one `psboot.ps5.started_from=` names, a warm reboot's `UUID=`, or `none`; else the first with the boot files
off the M.2 SSD, which the loader never reads), psboot kexecs that ESP's uboot-shim and psboot, with what the loader
handed over in front of its UKI and that ESP's `cmdline.txt`, to boot the same entry directly (`psboot.root=`,
`psboot.entry=`, `psboot.ps5.chained=1`): one more kexec on such a boot, and that psboot counts it. An entry edited in
the menu or given one-shot arguments boots without it, as does any when locked down, under `psboot.ps5.chained=1`,
or when that ESP's psboot is older than the one running.
psboot's directory (`psboot/config`, the boot logs, the remote keys) is the first FAT with the boot files, a USB
drive's before the M.2 SSD's, for both.

Beside `initrd.img`: `psboot-ps5`, `bundle-make`, `psbootctl`, `ps5-modprobe.conf`, `uboot-shim`, `LICENSES` and,
with modules, `psboot.efi`. With the installer too:
`stage1/build.sh out/initrd.img out/install.img <modules>`, and `ps5-install` beside them.
psboot-build, psboot-stub, `psbootctl`, the https plugin's program, the live /init, the files plugin and `LICENSES`
come from psboot's CI, `ghcr.io/<owner>/psboot:<commit>` for the commit the lock files pin
(`podman artifact pull`);
`PSBOOT_BUILD=`, `PSBOOT_STUB=`, `PSBOOTCTL=`, `PSBOOT_HTTPS=`, `PSBOOT_LIVE=`, `PSBOOT_FILES_PSB=`
and `PSBOOT_LICENSES=<file>` take others, such as a local psboot's. `uboot-shim` is
[`uefi/`](../uefi/README.md)'s with `shim/`.

Three options on psboot's command line are the shim's: `psboot.ps5.shim_display=0` leaves the TV dark until psboot's
kernel lights it, `psboot.ps5.shim_mode=<mode>` (`2160p60`, `1440p60`, `1080p120`, `1080p60`) takes that mode in place
of the one the TV asks for, and `psboot.ps5.shim_quiet=0` shows the kernel's messages over the logo.

With `psboot.ps5.boot_logs=1` (the kernel's command line, or `set` in psboot's), stage-1 keeps the shim's log and
psboot's kernel log (its last 256 KiB) at each boot in psboot's directory on the FAT with the boot files,
`psboot/shim.log` and `psboot/dmesg.txt` beside them, each written only when it changed; by default none are kept.
Anyone holding the USB drive can read them, and they name the Wi-Fi networks and Bluetooth pads psboot met, with
their addresses, as the kernel's log does. Without such a FAT (boot files from `/data`) none are kept. In the OS
the ESP of the root's own disk (the USB drive's FAT, the M.2 SSD's ESP) is on `/boot/efi` (`/boot` for composefs),
readable by root, mounted by the entry's own kernel arguments, which the install gives it; psboot mounts nothing
for it: `sudo cat /boot/efi/psboot/dmesg.txt`.

With `psboot.remote=1` (the kernel's command line, `psboot/config`, or `set remote=1` in psboot's), stage-1 runs
Dropbear (Alpine's) on port 22 for the public keys in `psboot/authorized_keys` on that FAT, the USB drive's or the
M.2 SSD's ESP, beside the boot files: `ssh root@<address>` into psboot's shell, no passwords. psboot's Remote shell
icon shows the address and the host key's fingerprint, new at each boot. Off by default; without that FAT there
are no keys and no server.

## Reboots

`psboot-ps5 load`, as the OS shuts down, makes a reboot a kexec into stage-1, so it stays in Linux. What systemd asks
of the next boot reaches psboot as on systemd-boot, in U-Boot's EFI variables that psboot saves at shutdown and
puts back:

```sh
sudo systemctl reboot --boot-loader-entry=ID   # that entry once (or: sudo bootctl set-oneshot ID)
sudo systemctl reboot --boot-loader-menu=30    # the menu, once
sudo systemctl reboot --firmware-setup         # a firmware reboot, back to the PS5 OS
```

The reboot parameter does the same: `sudo systemctl reboot entry=ID` (`menu=N`, `root=SPEC`), and
`sudo systemctl reboot ps5`. Bluetooth goes off before the kexec, and the Slim's (MT7961)
is reset too, as it does not come up after it otherwise.

## Rest mode

Off by default, and experimental upstream
([Suspend and rest mode](https://github.com/ps5-linux/ps5-linux-patches#suspend-and-rest-mode)):
`S3_RESUME_ENABLED=1` in the kernel's arguments turns it on, and the bundle then lets the OS suspend
(`ps5-rest-mode.service`). Without it, or on system software the kernel does not know, a suspend is refused.
Hibernation always is.

## The platform kernel

An image without a PS5 kernel (fedora-bootc, Bazzite… as they come) boots on the platform kernel: psboot's kernel
bundle ([Another kernel](../docs/bundle.md)) in the root's
`/var/lib/psboot/kernel`, for an image whose kernel does not set `CONFIG_X86_PS5`. Nothing is written into the image;
the bundle does not roll back with it, but an update keeps the one that ran before ("Previous kernel" among the
entry's versions in psboot's menu). `psboot.kernel=bundle` boots it for every entry, `entry` never.

A distribution's own installer image boots on it too: psboot's "Boot from file" (in Advanced) starts an ISO file from
any drive, on the bundle in `psboot/kernel/` on the FAT, and so does the system that puts on a USB drive until it has a
bundle in its own `/var`, which it fetches minutes after its first start. Every install puts that one there; an earlier
one gets it by `sudo ps5-install kernel --to /boot/efi/psboot` (`/boot/psboot` on composefs). It takes 45 MB. A FAT
holds no file over 4 GiB: larger images go on exFAT or ext4.

The kernel shows the M.2 SSD without the PS5 OS's areas at its two ends (`kernel/patches/ps5-m2-plain.patch`), a disk
like any other, once it has a GPT between them: `ps5-install init`, or an install that erases the SSD, writes one. An
SSD without it is shown whole, and an installer would erase the PS5 OS's areas: run `sudo ps5-install init` first
(in psboot's shell, `ps5-install init`). The
bundle makes such an SSD read-only in a live image, from a file or written to a drive, which it knows by the kernel's
arguments: `rd.live.image`, `root=live:`, `inst.stage2=` (Fedora, EL), `boot=casper`, `iso-scan/filename=`, `---`
(Ubuntu), `boot=live`, `findiso=` (Debian), `archisobasedir=`, `img_loop=` (Arch). **An image with none of them, or
started with them edited out, can erase those areas.** An installer has to make a GPT too: on an SSD wiped later, or
given whole to LUKS, LVM or a file system, the next start shows the PS5 OS's areas again and finds nothing of what was
put there; psboot's installer does not erase LUKS, LVM or a file system it finds there. A kernel without that patch
finds no partitions on the SSD, and `init` refuses to run on it.

The bundle has the rest of what the PS5 needs: warm reboots and boot counting (`psboot-ps5`,
`ps5-install` and psbootctl, in `/run/psboot-kernel/bin`, with their units), psboot for the FAT or ESP, the original
PS5's Wi-Fi firmware and the PS5's udev rules and arguments. The PS5 OS's Bluetooth pairings reach it in memory, not in
/var: `psboot-ps5 import-pairings` adds them to BlueZ's before bluetoothd starts, once each time they change, and a warm
reboot hands them to psboot's menu again. Bazzite's hardware setup sees the bundle's arguments, so it adds none of its
own that break the DualSense. An image without a setup of its own (Bazzite, fedora-bootc) asks for its first
user on the console, which takes a USB keyboard.

A system with a PS5 kernel of its own goes onto an image without one by `sudo ps5-install kernel`, then
`sudo bootc switch IMAGE`: /etc, /var and the users stay, and the system from before is the rollback. An install takes
the bundle of the image's distribution and version ([Packages](#packages)), for an image with OGC's kernel the one on
that, by os-release and the kernel's configuration, and `latest` or `latest-ogc` where there is none;
`PSBOOT_KERNEL_BUNDLE=REF` names another, for `ps5-install kernel` too. The channels' tags (`latest`, `beta`, `pre`, with a variant too) have their
signature checked: another, such as `pr-N`, is taken as it is.

CI compiles the platform kernel (the PS5 kernel source with `kernel/os.config`) as `psboot-ps5-os-kernel`, with
Fedora's Cyan Skillfish firmware, and pushes its bundle (`kernel/bundle.sh`: `platform/cmdline`, the firmware
uncompressed, `platform/run` and moal's options, and `ps5-install` as the updater) beside
psboot-ps5 as the artifact `ghcr.io/<owner>/psboot-ps5-platform` (`latest` from main, `pr-N`). Main's are signed
(cosign, without a key), and an install or an update takes them only as `ps5.yml` on main signed them. `ps5-install
kernel [ROOT]` puts it in the /var of ROOT (a root, mounted) or of the running system; the installer does that for an image
without a PS5 kernel. It has SELinux and AppArmor, and starts the one the image is made for
([What else it brings](../docs/bundle.md#what-else-it-brings)).

The tags with `-ogc` (`latest-ogc`, `pr-N-ogc`) are the same bundle on the kernel of the
[Open Gaming Collective](https://github.com/OpenGamingCollective/linux), Bazzite's: `kernel/ogc/merge.sh` merges the
PS5 patches into the release `kernel/ogc/ogc.rev` names, which a daily run moves to the one Bazzite's image has. It has
what Bazzite's kernel adds, such as the HDMI VRR changes; both have the AMD color properties Bazzite's Game Mode does
HDR with. A bundle is updated from the reference it came from, so a system stays on the kernel it chose; one of a
distribution's version gives way to the next version's after the system's upgrade.

The bundles come in psboot's channels too
([Another kernel](../docs/bundle.md)): `pre` has each commit of main,
tagged or not, as `latest` does until 0.2.0 is out, and `beta` what is ready for testers. `ps5.yml` run by hand on main
with a commit puts that one's bundles and boot files, as they were built, into `beta` or `latest`, signed as that.

## Packages

`kernel/packages/source.sh <out>` (`OGC=1` for Bazzite's kernel) makes source packages of the platform kernel for
Debian 13, Ubuntu 26.04, Arch, Fedora and EL 10: the kernel, and headers to build modules with, by DKMS
too. Each distribution compiles its own, and the kernel is named as that distribution's are, such as
`7.3.3+deb13+9-ps5` or `7.3.3-9.ps5.fc45.x86_64`. Debian's and Ubuntu's have AppArmor on, the
others SELinux. The sources are kernel.org's tarball and one patch, and the build needs no network. CI
(`ps5-packages.yml`) pushes them to the branch `obs`, from which `home:psboot:ps5` on the Open Build
Service, made by `kernel/packages/obs/setup.sh`, builds them; with the secret `OBS_TOKEN` (`osc token --create
--operation runservice`) CI tells it of new ones. `ps5.yml` makes
a bundle of each distribution's (`kernel/obs.sh`): `latest-debian-13`, `latest-ubuntu-26.04`,
`latest-arch`, `latest-fedora-45`, `latest-fedora-45-ogc` and `latest-el10` have the kernel that the headers package in that
distribution's repository is for. An install of such an image takes it (`crates/ps5-install/src/platform.rs` has the
list). A system on `latest` or `latest-ogc` stays there: `sudo PSBOOT_KERNEL_BUNDLE=<reference>
/run/psboot-kernel/update kernel` moves it, updates included.

A module by DKMS on a bootc image, with a bundle of Fedora or EL 10 and
[rpm-sysext](https://github.com/psboot-dev/rpm-sysext) 0.7.5 or later: `sudo rpm-sysext install dkms kernel-ps5-devel
<module's package>`. The bundle's `sysext-packages.toml` and the header of its kernel's RPM have such a layer's package
database name that kernel in place of the image's, and the layer for the next bundle is built before the restart into it.
Bazzite lets no `dkms` in before `sudo rpm-sysext override remove logitech-trueforce kmod-logitech-trueforce`, a module for
its own kernel.
The headers of a bundle's kernel and the four before it are at `https://platforms.psboot.dev/ps5-rpm/`
(`ps5-headers.yml`), as the Open Build Service keeps only its newest. Without a layer, `rpm -q` still names the image's
own kernel.

## The installer

Every root (ext4, btrfs or xfs, on bootc's ostree or composefs backend) comes from psboot's installer runtime, an OCI
artifact that `ps5-install` unpacks into RAM and chroots into to run its method. It is pinned by its digest
(`../install/pins/src/runtime.pin`); `runtime=` in the settings names another.

On a USB drive the root is the partition named `ps5root`, the FAT the one named `ps5boot`. With `usb_size=BYTES` in
its settings, which the payload writes for a drive without Linux, `ps5-install` takes the one USB drive of exactly
that size (none or several: it refuses, and it never takes the M.2 SSD) and, unless it has both partitions already,
erases it: `ps5boot` (FAT32) from 1 MiB to 500 MiB, `ps5root` after it to the end of the drive. With
`usb_data_gib=N` too (the payload's Check step, none by default) a third partition of N GiB goes at the end, exFAT,
named `psbootdata` (Microsoft basic data), for an image store or files; a drive that has `ps5boot` and `ps5root`
already is not partitioned again and gets none. A blank drive that holds an image store is not erased.

Stage-1 has `ps5-install` too: psboot's "Install from bootc" (in Advanced) chooses the image (one from an image store on
a drive, one of the images psboot names, or any reference typed), the M.2 SSD or a USB drive, the file system and the
backend, and runs `ps5-install auto` with those settings on psboot's own network. It names the drive by Linux's name and
size (`drive=sda` and `drive_size=BYTES`, refused when they do not name one disk): a USB drive named so is erased, all
of it, and gets the layout above; the M.2 SSD is installed to as with `target=m2`. psboot's "Try without installing"
boots an image stored with its live files (`store --live`) from the USB drive, in memory, by the live /init stage-1 has.

The method contract, version 5, is stated in [`docs/installer.md`](../docs/installer.md), which is the reference. With
`ps5-install` the method may rely on this:

- The method is `/usr/libexec/psboot-install/method`. `method contract` prints the contract the method speaks;
  `ps5-install` takes 5 and refuses a runtime whose method prints another, or fails.
- It runs chrooted into the runtime, as root, with `/dev` (the host's), `/dev/shm`, `/proc`, `/sys`,
  `/sys/fs/cgroup` (cgroup2) and `/tmp` mounted, the host's `/etc/resolv.conf`, and `PATH=/usr/sbin:/usr/bin`,
  `HOME=/root`, `TERM`, `LANG=C.UTF-8`, `METHOD_CONTRACT` and `METHOD_PLATFORM` in its environment. The host
  has `/var/lib/containers`, `/var/tmp` and `/run/udev`. Its mounts go when it is done.
- `method backends` prints the backends that the method installs on and the files an image must have for each. `ps5-install`
  refuses an image that lacks one: from an image store before it writes to the drive, else once it is installed.
- `install --image IMAGE [--source oci:DIR] --part PART [--esp ESP] [--home HOME] --filesystem ext4|btrfs|xfs --backend
  ostree|composefs --label LABEL [-- ARGS]` makes the file systems (FAT on ESP), installs IMAGE with ARGS, leaves
  the root mounted on `/target`, writable, and writes the installed tree's path to `/run/psboot-install/tree`. Its
  output is logged; `ps5-install` labels the root last and writes the boot files.
- `--source oci:DIR` (install, and `convert` through `ps5-install method`): IMAGE's OCI image layout
  is at DIR, `/run/psboot-install/source`, which `ps5-install` bind-mounts read-only from an
  image store. The method installs from it and fetches nothing for the image; the installed root follows IMAGE on
  its registry all the same. For any command, IMAGE is its `--image` when no word is `--source`; `ps5-install` knows
  nothing else of its options.
- `ps5-install method ARGS` runs the method with ARGS at the terminal, for its other commands, with
  `METHOD_COMMAND` (`sudo ps5-install method WORD [--target T]`, for its hints). `--target m2|usb` in ARGS
  becomes the drive's devices: `--root DEV --esp DEV --label LABEL` (the label when the root has none), on the
  M.2 SSD with `--format-esp` (the ESP holds nothing to keep). A method that leaves `/run/psboot-install/tree` tells
  `ps5-install` to put the image's psboot from that tree on the drive's FAT or ESP: over the one on the USB drive's FAT,
  or on the M.2 SSD's ESP, with the root's label in its `cmdline.txt`.
- `$METHOD_PLATFORM env` prints nothing, and `$METHOD_PLATFORM devices DEV` does nothing: the PS5's drives need neither.
  With an ESP after DEV (composefs on partitions divided by hand) it writes a udev database for bootc, in which that ESP
  is the drive's only one.
- Exit status 0 is done, 64 a usage error, anything else failed, with the reason in the output.

## Offline installs

An image store is `psboot/images/` at the top of a FAT, exFAT or ext4 file system, with an OCI image layout
(`oci-layout`, `index.json`, `blobs/sha256/`) for each image, runtime and kernel bundle, in directories as psboot's
[`docs/contracts.md`](https://github.com/psboot-dev/psboot/blob/main/docs/contracts.md) has them; an image's
`index.json` names it by its reference. With the image, its runtime and, for an image without a PS5 kernel, the platform
kernel's bundle in a store, `ps5-install` (stage-1's `auto`, `install`, and `method convert`) installs without the
network:

- It looks at every partition, and every whole disk without any, of the drives attached, but the M.2 SSD and what
  the install is about to write (a USB drive's `ps5root` and `ps5boot`, all of a drive it erases); a data partition
  that stays is looked at. Each FAT, exFAT or ext4 file system is mounted read-only, in the order of their names
  (`sda1`, `sda2`, `sdb1`).
- The image comes from the first layout, stores in that order and a store's layouts by name, that was stored by its
  reference or holds the digest the image names itself (`…@sha256:…`). The runtime is the one `ps5-install` pins, from
  the first layout in any store that holds it for the PS5 (amd64), else one stored with the image.
- Every blob taken is read and checked against its digest and size before the root is written; a bad copy
  stops the install with the blob's name. The image's layout is bind-mounted read-only into the runtime for the method
  (`--source`), and the runtime is unpacked from its own layout.
- What no store has comes from its registry, which takes the network. Without one and with something missing,
  `auto` stops and says how to store it. `auto` writes nothing (a blank USB drive is not partitioned, the M.2 SSD not
  erased) before the image and the runtime are found. The log and the progress page say where the image comes from:
  from the image store on `/dev/sdb1`, or from `ghcr.io`.

A store is trusted as much as the drive it is on: the digests are checked, and a stored kernel bundle's
signature as one from the registry; the images have no signatures to check.

Four ways to fill one, each storing the image as its tag is then, with the runtime:

- The payload's page: under Install Linux, pick the image, then "Only download to it" of a FAT or exFAT USB drive other
  than the one with Linux. The platform kernel's bundle goes with it. PS5 OS does
  not say whether a drive is FAT or exFAT, so the page keeps to FAT's 4 GiB a file.
- psboot's menu in stage-1: "Install from bootc", then "Download to a USB drive"; or "Try without installing", which
  downloads the image with its live files and boots it (or makes them for one stored without them). It runs
  `ps5-install store --to <partition> [--live] -- IMAGE` on the FAT or exFAT partition of a USB drive picked there,
  which writes nothing on it but under `psboot/images/`; Cancel stops it before it reads on.
- In Linux, with the network: `sudo ps5-install store IMAGE --to /dev/sdb1` (a partition, or the directory one is
  mounted on), IMAGE a reference. It checks that every file fits the file system and that there is room for what it
  downloads, before it downloads; a layout that holds the image as the registry has it is left as it is, and so is the
  stored image when the registry does not answer. Storing an image again after it changed downloads only the layers that
  changed: the rest move over from the earlier copy, which is then removed, and so is a `runtime-…` layout nothing in
  the store needs; directories of other names stay. The platform kernel's bundle goes with an image that has no PS5
  kernel. It refuses the M.2 SSD and the drive the running system is on.
- On a PC with skopeo, the drive mounted on `/mnt/usb`, into a directory NAME of the image's own:

  ```sh
  skopeo copy --override-os linux --override-arch amd64 docker://IMAGE oci:/mnt/usb/psboot/images/NAME:IMAGE
  ```

  That is the image alone: `ps5-install store` adds the runtime and the bundle, and finds the image there already.

## psboot's version

`../Cargo.lock`, `../uefi/Cargo.lock` and `payload/Cargo.lock` pin the psboot commit in `../psboot.rev`, and the tests refuse
another. The `bump` workflow moves them all to psboot's `main` in a `psboot-bump` pull request, daily and when started
by hand, once psboot's CI has published that commit's `ghcr.io/<owner>/psboot`, which stage-1's build takes by the
digest there, and with them the image the installer's test looks up (`tests/image`).

`psboot.efi`'s version, by which `psbootctl update` takes only a newer one, is that psboot's with this repository's
commit after it: `<psboot's version>^<time>g<hash>`. A release of this repository alone, between two of psboot's, is a
third word in `../psboot.rev`, `0.2.0-pre.4.1` on psboot 0.2.0-pre.4, which stands in place of psboot's version there and
in the Macs' `psboot.efi`. The next bump takes it out.

## Credits

The boot logo and the BGRT's word psboot are [psboot](https://github.com/psboot-dev/psboot)'s (`crates/lib/psboot-logo`
there, with their credits: Tux by Larry Ewing and Garrett LeSage, CC0; Terminus Font, SIL OFL 1.1).

## License

Apache-2.0; `payload/` GPL-3.0-or-later (ps5-payload-sdk, ps5-rust and the loader built into it). `LICENSES`, in the
`psboot-ps5` artifact and each kernel bundle, names what their files hold, with its licence and source: the kernel's parts
(`kernel/licenses.sh`), Alpine's packages in stage-1 (`stage1/packages.sh`), the firmware, the crates and psboot's own.
