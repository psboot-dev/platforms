# The installer

`install/psboot-install` puts a bootc image on a drive: on a Mac as it is, in the PS5's `ps5-install` as a library. psboot's
menu ("Install from bootc") starts it by psboot's
[installer protocol](https://github.com/psboot-dev/psboot/blob/main/docs/contracts.md#installer-protocol-2). It makes the
root with its runtime, by the contract below, and shows `install/partitioner`, a partitioning tool, for "Partition".

## Install method contract, 5

The installer (psboot-install, the PS5's ps5-install) unpacks its runtime and runs the runtime's method
chrooted into it. The method knows how the images install; the installer knows the platform and its drives.

The runtime is `ghcr.io/<owner>/install-runtime`, an OCI index for amd64 and arm64 of an artifact with one
layer, a `tar.zst` of its file system. `install/runtime.sh` builds it from `install/runtime` and the method,
`install/psboot-method`; `.github/workflows/install.yml` pushes it. Its tag
`contract-<n>` is the newest build whose method speaks contract n, and `latest` the newest of all. A build is never
deleted, so a digest stays good. psboot-install, and with it every platform's installer, names its runtime by digest
(`install/pins/src/runtime.pin`): a pull request that raises the contract moves that pin too.

- The method is `/usr/libexec/psboot-install/method` in the runtime.
- `method contract` prints the number of the contract the method speaks and exits with 0. The installer runs it first
  and refuses a runtime whose method prints another than its own, or fails.
- The method runs as root with an empty environment but `PATH=/usr/sbin:/usr/bin`, `HOME=/root`, `TERM` (`dumb`, or
  `linux` at a terminal), `LANG=C.UTF-8`, `METHOD_CONTRACT` with the installer's contract, `METHOD_PLATFORM` and the
  installer's own variables for `METHOD_PLATFORM`. It refuses to run by another contract than its own.
- Mounted in the runtime: the host's `/dev`, a tmpfs on `/dev/shm`, `/proc`, `/sys`, cgroup2 on `/sys/fs/cgroup` and
  a tmpfs on `/tmp`. The runtime has a copy of the host's `/etc/resolv.conf`. The host has `/var/lib/containers`,
  `/var/tmp` and `/run/udev`. The installer takes these mounts away when the method is done.
- `backends` prints the backends the method installs on, the one to offer first at the top: a line `NAME` for one that
  takes any image, else a line `NAME PATH WHAT` for each file an image must have for it. PATH is
  from the image's root, with one `*` for any characters of a name; `initramfs:PATH` is a file in the initramfs beside
  the image's kernel (`usr/lib/modules/*/initramfs.img`). WHAT is the file's name for the user. The
  installer asks before it writes to a drive, and refuses a backend that is not there, or for an image in an image
  store that lacks one of the files. A registry's image it looks in once the method has installed it, before it sets
  the root's label.
- `install --image IMAGE [--source oci:DIR] --part PART [--esp ESP | --shared-esp ESP] [--home HOME]
  --filesystem ext4|btrfs|xfs --backend ostree|composefs --label LABEL [-- ARGS]` makes the root's file system
  on PART, installs IMAGE there with ARGS, leaves the root mounted writable on `/target`, and writes the path of the
  installed tree, in the runtime, to `/run/psboot-install/tree`. `--esp` is formatted (FAT) for the
  root's boot files; the method puts no loader there, which is the installer's to write, and needs none in the image.
  `--shared-esp` (composefs only) keeps the platform's loader: it is not formatted, every file on it before is there
  after, the same (what is too large to copy is compared by size and time), and the root's boot entry and kernel go
  beside them, but none of the image's `loader/loader.conf` and Secure Boot keys (`loader/keys/`), which the loader would
  read for every system there. The method refuses one with another system's boot entries, with a `loader/loader.conf` or
  with less than 320 MiB free. The installer sets the root's label last, then
  writes the platform's boot files: a root without its label is an unfinished install.
- `--home HOME`: the partition HOME has an ext4, btrfs or xfs file system, which the installed system mounts as `/home`,
  read-write, in every later deployment too. The method writes nothing to HOME, and fails before it writes PART when it
  cannot do this. Without it, `/home` is in the root.
- `--source oci:DIR`: DIR is `/run/psboot-install/source`, a read-only OCI image layout that holds IMAGE's manifest and
  no other. The method installs from it and fetches nothing for the image. The installed root follows IMAGE on its
  registry all the same.
- `METHOD_PLATFORM` is a program that does the platform's steps. The method asks for these only:
  - `env`, before anything else in every command but `contract` and `backends`: it prints `KEY=value` lines, the
    environment the platform's drives need, which the method sets for itself and the tools it runs. None for
    psboot-install.
  - `devices DEV`, before anything reads udev's database (`bootc install`, lsblk): the database for DEV's disk where
    udev cannot write it.
  - `devices DEV ESP`, with `--shared-esp`: a database in which ESP is the only ESP of DEV's disk.

  A step the installer does not know fails.
- An installer may run the method with other arguments at a terminal (`ps5-install method ARGS`, `psboot-install
  method ARGS`), with `METHOD_COMMAND` naming that command for the method's hints. A command that installs an image
  takes it as `--image IMAGE`, as `install` does: the installer then looks for IMAGE in the image stores and adds
  `--source` where it finds it. `--target T` is the installer's: it stands for a drive, which the method gets as
  `--root DEV --esp DEV --label LABEL`, and `--format-esp` when nothing on that ESP is to be kept. After a
  command that wrote `/run/psboot-install/tree` the installer writes the platform's boot files from that tree.
  psboot-method's `convert` is such a command; a method may have none.
- Exit status 0 is done, 64 is a usage error, and anything else failed, with the reason in the output.
