# Another kernel

A machine that needs its own kernel (a PS5, a Mac) can still boot an image as it comes, Fedora's or a plain bootc one:
the root's `/var/lib/psboot/kernel` has a kernel bundle, which psboot boots in place of the entry's kernel when that
kernel sets none of the bundle's `native` configuration symbols, with the entry's own initramfs and the bundle's archive
after it. The archive has the kernel's modules, its firmware and a unit that, before udev, copies them and the bundle's
run files to `/run`; in the OS the modules are bound over an image's `/usr/lib/modules`, firmware is looked up there
first (`firmware_class.path=`), and `<updater> kernel` fetches the bundle again, when its artifact changed, as "Updates"
below has it. The bundle the system runs on then stays as `kernel.previous`, whatever number of updates come before the
next start: when a new kernel does not start, "Previous kernel" among an entry's versions in the menu boots on that one,
once, and `psboot.kernel=previous` always.

psboot does so by itself after two boots on a new kernel that did not get to the OS's `default.target`: it counts them
in the bundle's `tries`, on the root's disk, and such a boot restarts on a panic (`panic=30`) and in place of dracut's
emergency shell. That one is then "Newest kernel" among the versions, and an update that brings another is tried
again.

On a UEFI machine psboot-stub starts an entry itself where it can, from its menu too, and sees no bundle in `/var`: in a
system that psboot started, `psbootctl setup` and `psboot-install kernel` make an empty `psboot/kernel/` on its ESP,
which has psboot's Linux boot every entry (PCR 4, 9 and 12 change once). `psbootctl setup ROOT` for another system
does not: that one starts without the bundle until `psbootctl setup` ran in it once.

A bundle that cannot be read, or has no room in memory, brings the menu back with the reason when the entry's own
kernel does not run on the machine or another was picked, and counts as a boot that failed; any other entry then boots
its own kernel.

The bind hides the image's own kernel folders while the OS runs: a tool that looks at the image's kernel there (kdump,
`dracut`, `rpm -V`) sees the bundle's. Modules a system extension has for the bundle's kernel (DKMS's, a kmod package's)
are used too. Nothing in the image changes, so the image updates and rolls back as it always does; the kernel is the
bundle's whatever deployment boots. With a TPM the bundle's kernel and the initramfs as it boots are measured into PCR
11, for a UKI too: what is sealed to that UKI does not open.

A distribution installed from its packages boots on a bundle too: `bundle/tests/classic.sh` boots Fedora 45, Debian 13, Ubuntu
24.04 and 26.04, Arch, openSUSE Tumbleweed and AlmaLinux 10 so. `psbootctl setup [ROOT]`, from the platform's psboot.efi
(`sh psboot.efi setup /mnt`), puts the bundle there; run in the system itself, it also runs the platform's `hook`
("The contract", below). The modules are bound beside the distribution's own there, whose package manager goes on
updating its kernels: psboot boots the bundle in their place, with their initramfs. Its initramfs must start systemd
(dracut's; mkinitcpio's with the `systemd` hook, Arch's default) or be initramfs-tools' with busybox (Debian's and
Ubuntu's default); `psbootctl setup` refuses others it knows; "Without systemd" has the rest. `/var`
may be a btrfs subvolume or a file system of its own that `/etc/fstab` names, but not in LUKS when `/boot` is not:
psboot then opens nothing, and boots the entry's kernel. "Previous kernel" is in the menu only where `/var` is with the
root psboot lists; the return after two failed starts works everywhere.

## Updates

The bundle is updated with the OS: once bootc or rpm-ostree has staged a new image, whoever asked for it (a person,
`uupd`, a timer), `psboot-kernel-staged.path` starts `psboot-kernel-update.service`, and one restart brings both.
`bootc-fetch-apply-updates.service`, which restarts by itself, waits up to half an hour for the bundle; `bootc upgrade
--apply` by hand does not, and the bundle comes one restart later. Five minutes after a restart it looks once more, for
an update the restart came before, or the bundle for the distribution's new version. One that fails is tried again every
15 minutes, six times in all. Nothing else fetches one; `sudo systemctl mask --now psboot-kernel-staged.path
psboot-kernel-due.timer` turns this off too.

They do not go back together: after `bootc rollback`, or on a pinned deployment, the old image runs on the new bundle.
The kernel before it is "Previous kernel" in the menu, or `sudo psbootctl config set psboot.kernel=previous` until a bundle that
works is out (`config unset psboot.kernel`).

- `sudo systemctl enable --now bootc-fetch-updates.timer` looks for the image's next version every four hours and stages
  it, without the restart of `bootc-fetch-apply-updates.timer`; not on battery, nor on a network NetworkManager has as
  metered. An image that updates itself (Bazzite, Bluefin and Aurora by `uupd`) needs none, and one with packages layered
  by rpm-ostree has `rpm-ostreed-automatic.timer` instead, with `AutomaticUpdatePolicy=stage` in
  `/etc/rpm-ostreed.conf`.
- A system installed from packages stages nothing: `sudo systemctl enable --now psboot-kernel-update.timer` updates its
  bundle a few minutes after each boot and daily.
- `sudo systemctl restart psboot-kernel-update.service` updates it now.

The bundle enables neither timer; one that is enabled stays so over updates and restarts. Their units are the bundle's:
on the entry's own kernel neither runs, and the image needs `bootc-fetch-apply-updates.timer` or another way to update.
Disable them before "Off again".

## Without systemd

What a bundle does for a system is in scripts for any init, in `/run/psboot-kernel`; systemd's units only say when they
run:

| Script | When | systemd | OpenRC |
|---|---|---|---|
| `initrd.sh`, in the archive | in the initramfs, before udev | `psboot-kernel-initrd.service` | psboot's `rdinit=` |
| `os.sh` | in the OS, before anything loads a module | `psboot-kernel.service` | `psboot-kernel`, in `sysinit` |
| `good.sh`: marks the bundle as good | once the system is up | `psboot-kernel-good.service` | `psboot-kernel-good`, in `default` |
| `up.sh`: `good.sh`, and an update 5 minutes later and daily | in the background, once the system is up, if enabled | `psboot-kernel-update.timer` | `psboot-kernel-up`, once added to `default` |

psboot looks at the root's `/sbin/init`, or what `init=` names. Where that is neither systemd nor a script that starts
it, and the entry has an initramfs, it adds a first program for that, which puts the bundle's files in `/run` but the
units, then runs the initramfs' own `/init`. OpenRC takes no services from `/run`: `psbootctl setup` writes the three to
`/etc/init.d`, where they do nothing on the system's own kernel (`rc-update add psboot-kernel-up default` turns on daily
updates). An entry without an initramfs gets none of the bundle's modules. `bundle/tests/classic.sh` boots Alpine so. Busybox'
mdev, Alpine's default, sees what is plugged in later only on a kernel with `CONFIG_UEVENT_HELPER`: on another, use udev
(`setup-devd udev`). With another init `psbootctl setup --force` puts the bundle there, and two services of your own run
`os.sh` and `good.sh`, or `up.sh` for updates too.

Only with systemd: boot counting (`psboot.counted=`), psboot's own updates on the ESP (`psbootctl update` by hand does
one), the first user, a system extension's modules, and the units a platform adds.

## An initramfs of busybox and a script

namiOS' initramfs loads its own kernel's modules by a list, without udev, and its system mounts a new `/run` before it
starts systemd: neither the archive's units nor its files would get there. Where the initramfs' `/init` begins with
`#!/bin/busybox sh`, psboot adds a first program here too:

- in the initramfs it loads the bundle's modules in place of the list's, then those for the devices there are, until the
  system starts
- the bundle's `/run` goes along to the system below `/dev`. The system's init, a bash script, runs as it is, and right
  before it starts systemd the files go into the new `/run`: from there on the units do what they do elsewhere

`bundle/tests/namios.sh` boots an ISO of that shape made of a Fedora image and a drive with it installed, or namiOS' own
ISO. namiOS' ARM ISO (0.51.0), written to a USB drive, boots so on a MacBook Pro 14" (M2 Pro), its GPU's driver with it. Installed, namiOS boots by its
own entries on the bundle in psboot's directory, as a live image does; never let its installer have a Mac's internal
disk, which it only takes whole.

## Off again

`rm -r /var/lib/psboot/kernel*`, and `rmdir` of the empty `psboot/kernel` on psboot's ESP (`/boot/efi/psboot/kernel`),
then a restart: psboot boots the entries' own kernels. Under OpenRC also
`rc-update del psboot-kernel sysinit`, `rc-update del psboot-kernel-good default`,
`rc-update del psboot-kernel-up default` and `rm /etc/init.d/psboot-kernel*`.

## Live images

A live image, and what its own installer puts on a disk, has no bundle yet: psboot boots both on the one in `kernel/` in
its own directory (`psboot/` on its ESP), when there is one. `psboot-install kernel --to <that directory>` puts the
platform's there, its signature checked as for a root; psboot itself checks none, as for any bundle, and under Secure
Boot takes nothing from there. `psbootctl setup` in the installed system, or its bundle's first update, gives it its own
in its /var, and psboot boots that from the next start, or its own directory's again once that one failed twice. A live
image's kernel is taken as one the machine does not run (`psboot.kernel=entry` boots it all the same).

## What else it brings

The bundle also brings what an image not made for psboot lacks: conditions that skip bootupd's and greenboot's GRUB
units where there is no `/boot/grub2/grubenv`; a first user, asked for on tty1 (not on a serial console), where nobody
can log in and the image has no setup of its own (`systemd.firstboot=no` turns that off), in the `sudo` or `wheel`
group, or root's password where neither sudo nor polkit makes such a group administrators; with
`PSBOOT_BUNDLE_PSBOOTCTL=`, psbootctl in `/run/psboot-kernel/bin` and its units, so that boot counting
(`psboot.counted=`) works; and with `PSBOOT_BUNDLE_EFI=`, psboot itself, for installs and updates of the ESP.
An image whose own kernel prefers AppArmor to SELinux (its configuration's `CONFIG_LSM`: Debian, Ubuntu) gets
`security=apparmor`, where its entry has no `security=`: a kernel with both starts the one. `lsm=` in the entry goes
before it.
`PSBOOT_BUNDLE_RUN=` puts a platform's own units, udev rules and, in `psboot-kernel/bin`, programs beside them.

What the machine wants and is not the kernel's (a Mac's speakers need a daemon) is the platform's own affair: a program
`hook` among `PSBOOT_BUNDLE_FILES=`, which an install runs for the new root once the bundle is in it, `psbootctl setup`
for the system it runs in, as `sudo /var/lib/psboot/kernel/hook setup /` does, and with systemd the bundle itself, each
time a system came up on it ("The contract", below).

## Making one

`bundle-make <modules> <out>` (`bundle/make`) makes one (without arguments it says what it takes): `vmlinuz`, `bundle.img`, `cmdline`
(arguments the entry gets where it names no such key), `release`, `native`, and `esp`, files of the ESP psboot was
started from to unpack after the archive (a Mac's `vendorfw/firmware.cpio`), `units`, and with `PSBOOT_BUNDLE_EFI=`
`psboot.efi` and `uboot-shim`. A platform pushes them as an OCI artifact, a layer a file by its
`org.opencontainers.image.title`; `psboot-install kernel [ROOT]` puts that in a root's /var, and an install puts it in
the new root's when the image needs it and the installer's config names it with `kernel=` (a platform's own installer:
`Platform::kernel_bundle`). With its `native` symbols beside it (`native=`), an install without the network knows an
image's kernel the machine runs; without them, such an install stops before it writes anything. `psboot-install store`
keeps the bundle beside an image that needs it, in the image
store's `psboot/images/kernel-<12 hex digits of its digest>`, where an install takes it from first.

A platform's workflow can sign its bundle with cosign, without a key (`PSBOOT_BUNDLE_IMAGE=` and `PSBOOT_BUNDLE_SIGNER=`
of bundle/make, `signer=` of the config; "The contract" has the files): psboot-install then
takes nothing else under that name, and nothing signed before the bundle there. `psboot-install signed` checks one
before it is pushed.

A platform can push its bundle in three channels, the tags `latest` (releases; each commit of main until 0.2.0 is out),
`beta` (a prerelease for testers) and `pre` (every prerelease; a platform may push each commit there), each with
`-<variant>` after it for a variant. `sudo /run/psboot-kernel/update kernel --channel beta` moves a system there, and
its later updates follow; `--channel latest` goes back, to an older kernel too, while psboot on the ESP stays until a
newer one comes.

## The contract, 1

`/var/lib/psboot/kernel/` in an installed root (`bundle/format`): the kernel psboot boots in place of
the entry's when the entry's kernel sets none of `native`'s symbols.

| File | Written by | Read by | Holds |
|---|---|---|---|
| `vmlinuz` | bundle/make | psboot | The kernel. |
| `bundle.img` | bundle/make | psboot | A zstd cpio archive the kernel unpacks after the entry's initramfs: the kernel's modules, firmware, `PSBOOT_BUNDLE_RUN=`'s files and the unit that copies them to `/run`. |
| `cmdline` | bundle/make (`PSBOOT_BUNDLE_CMDLINE=` after its own `firmware_class.path=`) | psboot | Kernel arguments the entry gets where it names no such key. `#` starts a comment. |
| `release` | bundle/make | psboot, psboot-install | The kernel's release. |
| `native` | bundle/make (`PSBOOT_BUNDLE_NATIVE=`) | psboot, psboot-install | Configuration symbols of a kernel the machine runs (`CONFIG_X86_PS5`), one a line. |
| `esp` | bundle/make (`PSBOOT_BUNDLE_ESP=`), optional | psboot | Files of the ESP psboot was started from to unpack after the archive, one path a line. |
| `units` | bundle/make | psboot-ps5 | The systemd units the archive brings the OS, one a line; a bundle without the file brings none that are counted on. |
| `psboot.efi`, `uboot-shim` | bundle/make (`PSBOOT_BUNDLE_EFI=`), optional | psboot-install, `psboot-update.service` | psboot for the ESP: an install takes it before the image's own, the unit puts it there when newer. |
| `*.psb`, `boot.bin` | the platform (`PSBOOT_BUNDLE_FILES=`), optional | `psboot-update.service` | What comes with that psboot where the ESP has it already: psboot's plugins, a Mac's `m1n1/boot.bin`. |
| `hook` | the platform (`PSBOOT_BUNDLE_FILES=`), optional | psboot-install | The platform's own program for what its machine wants of a system beside the kernel, below. psboot-install makes it executable. |
| `format` | bundle/make, optional | psboot, psboot-install | The number of this contract; none is 1. |
| `digests` | psboot-install | psboot, psboot-install | The digests of the artifact's layers the files came from. |
| `image` | psboot-install | psboot-install | The artifact's reference. |
| `signed` | psboot-install | psboot-install | When the bundle was signed, in unix seconds, if its signature was checked. |
| `signer` | psboot-install | psboot-install | `<reference> <workflow>`: who signs the artifact `image` names, if that is known. |
| `tries` | psboot, the OS | psboot, psboot-install | How often psboot may still try the bundle, or `good` once a system came up on it. None: a new one. |

- psboot boots a bundle only where `vmlinuz` and `bundle.img` are files. One whose `format` is higher than it knows it
  leaves alone: `kernel.previous` boots, else the entry's own kernel. psboot-install does not take such a one.
- psboot-install writes a new bundle in `kernel.new` beside it, then swaps the two directories in one step: psboot
  finds the old bundle or the new one, whole. A second run waits up to 15 minutes, then fails:
  `/var/lib/psboot/kernel.lock` is locked (flock).
- `/var/lib/psboot/kernel.previous/`: the bundle before it that a system came up on, whole, with the same files.
  `psboot-install kernel` in the OS keeps the one the system runs on there before it swaps; one never booted is not
  kept, and one with the kernel of the new bundle only where there is none with another. psboot boots it when asked to
  (`psboot.kernel=previous`, "Previous kernel" among the entry's versions).
- `/run/psboot-kernel/digests` in the OS: the `digests` of the bundle psboot booted, which psboot adds to the archive's
  `usr/lib/psboot-kernel/run/`. Without it no bundle counts as the running one.
- While there is a `kernel.previous` with other `digests`, psboot tries a bundle not marked `good` twice, each boot
  counted in `tries` before it, then boots `kernel.previous` in its place until an update brings another. psboot adds
  `psboot-kernel-good.service` to the archive's `usr/lib/psboot-kernel/run/`, which writes `good` after
  `default.target`; a bundle needs nothing for it. A root psboot cannot write to (hibernated, say) is not counted.
- `hook <event> <root>`: `<root>` is where the system is that it is for, writable, with its /var in place; the bundle's
  other files are beside the program (`${0%/*}`). psboot knows nothing of what it does. `install`: a new root, never
  booted, once the bundle is in it; run by psboot-install in the installer's runtime (a shell and the usual tools are
  there, / is a mount, the machine's /dev, /proc and /sys, a /tmp and the install's /etc/resolv.conf), without a
  terminal. Nothing is mounted in `<root>`: a hook that chroots into it mounts what it needs there, and unmounts it. The
  network is the install's, and an install from a drive may have none. `setup`: the system that runs, its root `/`; run
  by `psbootctl setup` there, or whoever sets a bundle up, as root. `good`: the system that runs, its root `/`, once it
  came up on this bundle and `tries` is `good` (where psboot counts none, once it is up on this kernel); run at each
  such start, as root, by the bundle's `psboot-kernel-hook.service`, so only where the init is systemd. It may be run
  again, and does nothing and exits 0 for an event it does not know: a new event does not raise this contract's number.
  Its output goes to the log. Any exit status but 0 is a failure, which is logged and stops nothing: what a boot needs is
  not for the hook.
- The artifact: an OCI artifact, a layer a file, named by its `org.opencontainers.image.title`. `vmlinuz`,
  `bundle.img`, `cmdline`, `release` and `native` must be there, and no file may be over 256 MiB: psboot-install
  takes none, and bundle/make fails. psboot-install puts every other file it has beside them too, also one it
  does not know, but names with a `/` or a dot in front and those it writes itself. The updater of the bundle that runs
  fetches the next one: a reader treats a new file as one that may be missing. `PSBOOT_BUNDLE_FILES=` of
  bundle/make adds a platform's own. platforms pushes `ghcr.io/<owner>/psboot-ps5-platform:latest`
  and `ghcr.io/<owner>/psboot-asahi-platform:latest`.
- Signed, it has two more files: `SHA256SUMS` (bundle/make with `PSBOOT_BUNDLE_IMAGE=`), `# psboot kernel bundle
  <reference>` and then sha256sum's line for each file, and `SHA256SUMS.sigstore.json`, a Sigstore bundle of it by a GitHub
  workflow: `cosign sign-blob --yes --bundle SHA256SUMS.sigstore.json SHA256SUMS`.
- Who signs it: `signer=` beside `kernel=` in psboot-install's config, `Platform::kernel_signer` in a platform's
  installer; in the OS, `/run/psboot-kernel/signer` from the running bundle (`PSBOOT_BUNDLE_SIGNER=`: the reference,
  a space, the workflow), else the bundle's own `signer`. The platform's variants (below) have its signer. The workflow
  is as its certificate names it:
  `https://github.com/<owner>/<repo>/.github/workflows/<file>@refs/heads/main`. psboot-install refuses a bundle of
  exactly such a reference that the workflow did not sign, or signed before the one there of that reference, or that has a
  file the list does not have or lacks one it has. An install checks this before it writes the disk. An artifact's
  channels, the tags `latest`, `beta` and `pre` and those with `-<variant>` after them, have one signer, and each its own
  list, which names it. psboot-install reads another reference (`PSBOOT_KERNEL_BUNDLE=`, `:pr-N`), and any without a
  signer, unchecked.
- Sigstore's roots are the ones built into psboot-install, so a check needs no network; an installer older than a
  change of those roots refuses what is signed after it.
- Which artifact: `PSBOOT_KERNEL_BUNDLE=`, else the bundle's own `image`, else the platform's: `kernel=` in
  psboot-install's config, `Platform::kernel_bundle` in a platform's installer. `native=` there gives the symbols
  without the registry. `variants=` and `Platform::kernel_variants` name others for some images, as pairs of a
  condition and an artifact, the first that fits: `CONFIG_X`, an image whose own kernel sets the symbol (OGC's on a PS5,
  an EL's on a Mac); `arch` or `fedora:45`, one with that `ID` or `ID_LIKE` in its os-release, and that `VERSION_ID` or a
  minor version of it; or several with commas between them, which all fit. In an OS, where the updater has no config,
  they are in `/run/psboot-kernel/variants` from the running bundle, in the form of `variants=`: the platform puts the
  file in `PSBOOT_BUNDLE_RUN=`'s `psboot-kernel/`. One that an install
  cannot have, or that a store lacks, is fetched after the first start, its signature checked as the platform's.
- `psboot-install kernel` keeps to the bundle's own `image`, with one exception: a variant for a distribution's version
  that the system no longer is, after its upgrade, gives way to the one with the same symbols for the version it is, if
  there is one.
- In an image store: `psboot/images/kernel-<12 hex>/`, an OCI image layout of the artifact, the 12 hex digits the
  first of its manifest digest, its `index.json` naming it by the artifact's reference. `psboot-install store` writes
  it; an install reads it before the registry.
- `kernel/` in psboot's own directory: a bundle for an entry whose /var has none, or one of a newer format, when its
  kernel is not one the machine runs. The kernel of an entry whose root psboot does not find or open, a live image's or
  one in LUKS, is not, unless `config-<release>` beside it says so. It also stands in for `kernel.previous` where there
  is none: another bundle in /var then has its tries counted, and this one boots after them. Of the
  files above it has `vmlinuz`, `bundle.img`, `cmdline`, `release`, `native`, `esp`, `format`, `digests`, `image` and
  `signed`. `psboot-install kernel --to DIR` writes it, by the way of `kernel.new`, and always the platform's usual one,
  not a variant. It has no tries of its own. Not read under Secure Boot.
- `/var` is a layout's (bootc's), else the root's own: in the subvolume `rootflags=subvol=` names, or where the root's
  `/etc/fstab` mounts it from.
- `/usr/lib/modules/<release>/` (`/lib/modules/<release>/` where only that is there), empty, in a root installed from
  packages: `psboot-install kernel` makes one for each
  bundle, the bundle's unit where it can, and that binds its modules to it. Without it, as in an image, the unit binds
  the modules over all of `/usr/lib/modules`.
- In the OS: `psboot-kernel-update.service` runs `/run/psboot-kernel/update kernel`, not where `/var/lib` is in memory
  (a live image). `psboot-kernel-staged.path` starts it when `/run/ostree/staged-deployment` or
  `/run/composefs/staged-deployment` changes, `psboot-kernel-due.timer` five minutes after a start with
  `/var/lib/psboot/kernel.due`, an empty file: made for each staged image, and by an install whose variant is still to
  come, and removed by an update that ends well with no image staged. A drop-in of `bootc-fetch-apply-updates.service`
  stages the image and waits for that update before the unit's own command restarts. `psboot-kernel-update.timer`, daily,
  and `bootc-fetch-updates.timer` are off until enabled. `update` is `PSBOOT_BUNDLE_UPDATER=`: psboot-install or
  ps5-install. Its service lets it write below `/var/lib/psboot`, in `/usr/lib/modules` and in a `/tmp` of its own,
  nowhere else; `psboot/kernel/` on psboot's partition it makes by a mount of its own.
- Modules of a system extension for the bundle's kernel, in `/usr/lib/modules/<release>/extra` and `updates`, are copied
  to `updates/below` of the bundle's whenever `systemd-sysext.service` starts or reloads, by a drop-in of that.
- systemd's files are in the archive's `usr/lib/psboot-kernel/run/systemd/` and nowhere else below `run/`: where the root's
  init is not systemd (`/sbin/init`, or the entry's `init=`), psboot adds `usr/lib/psboot-kernel/init` to the archive and
  `rdinit=` with it to the arguments, which takes that directory away, runs `usr/lib/psboot-kernel/initrd.sh` with an
  empty `/run` mounted, then the initramfs' `/init`. Such a system runs `/run/psboot-kernel/os.sh` before it loads modules
  and in the background, once it is up, `/run/psboot-kernel/good.sh`, or `up.sh` there for updates too; `psbootctl setup`
  writes OpenRC's services for the three, `up.sh`'s in no runlevel.
- What a platform does once a bundle came up good is its hook's, at `good`. What that has to wait for besides is an
  `After=` in a drop-in of `psboot-kernel-hook.service`, among `PSBOOT_BUNDLE_RUN=`'s files.
- Programs in the archive's `usr/lib/psboot-kernel/run/psboot-kernel/bin/` (`PSBOOT_BUNDLE_RUN=`'s, and psbootctl with
  `PSBOOT_BUNDLE_PSBOOTCTL=`) are in `/run/psboot-kernel/bin/` in the OS, with SELinux's label of `/usr/bin/true`.
- Boot counting: a deployment without its own `psboot-bless.service` is counted when it boots the bundle and `units`
  names one, in `kernel.previous` too where that is.
- `psbootctl setup [ROOT]` runs `setup [ROOT]` of `usr/lib/psboot/psboot-install` in psboot.efi's initramfs, with
  `--config` and `etc/psboot/install.conf` when that is there. A platform with an installer of its own has a link to it
  at that path. It does what `kernel [ROOT]` does, writes OpenRC's services where that is the init, and without ROOT then
  runs the bundle's `hook setup /`, when there is one.

Only a breaking change raises the number: a file removed or renamed, a meaning or type changed, or something added that
a reader must understand to work.
