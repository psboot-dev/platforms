# platforms

[psboot](https://github.com/psboot-dev/psboot) on the machines that need more than its own builds:

- [`ps5/`](ps5/README.md): the PlayStation 5, installed by a payload, <https://psboot.dev/ps5>
- [`asahi/`](asahi/README.md): Apple Silicon Macs, installed from macOS with Asahi Linux's installer,
  <https://psboot.dev/asahi>
- [`pc/`](pc/README.md): a PC with a BIOS and no UEFI
- [`web/`](web/README.md): a browser, <https://platforms.psboot.dev/web/>

Each platform takes what it needs of the shared parts. [`bundle/`](bundle) is the first two's: `bundle/boot`, psboot's
plugin that boots a kernel bundle, and `bundle/make`, which makes one; [docs/bundle.md](docs/bundle.md) has how it
works, and the contract between them. [`install/`](install) is the installer behind psboot's "Install from bootc":
[docs/installer.md](docs/installer.md). [`uefi/`](uefi/README.md) is U-Boot as UEFI for the machines whose firmware has
none, the PS5 and a BIOS PC.

All are built from the psboot commit in `psboot.rev` (`<commit> sha256:<hex>`, the digest of the manifest of
`ghcr.io/<owner>/psboot:<commit>`); the first two give a system without a kernel for its machine a
[kernel bundle](docs/bundle.md).

## CI

| Workflow | |
|---|---|
| `ps5` | the PS5's boot files and kernel bundles |
| `ps5-payload` | the PS5's payload and its directory of the site, after `ps5` on main |
| `ps5-packages` | the PS5's kernel as packages of the distributions |
| `asahi` | the Macs' installer repository, which is their directory of the site, and kernel bundles |
| `asahi-stock` | stock images on the Macs' bundles in QEMU |
| `asahi-aurora` | the same with Aurora Silicon's kernel, an experiment |
| `bundle` | a kernel bundle under a bootc install and eight distributions in QEMU |
| `install` | the installers' runtime and partitioning tool, and installs through them |
| `install-bump` | weekly, a pull request for the installers' pins, after an install of every image psboot's menu names |
| `pc` | psboot-bios and the uboot-shims, started in QEMU, and their directory of the site |
| `web` | the page, its boot tests and its directory of the site |
| `web-bootc` | by hand, bootc images in the page's psboot |
| `tests` | the crates and the PS5's payload, `psboot.rev` against the lock files |
| `bump` | daily, a pull request for each pin that moved; psboot's moves every platform |
| `release` | by hand on main, the tag and the GitHub release of this repository alone (`psboot.rev`'s third word, `.github/release-notes.md`) |
| `trial` | the scripts of what only main runs, in a pull request that changes them |
| `site` | <https://platforms.psboot.dev>: `ps5/`, the payload manager's repository, `asahi/`, the installer's, `pc/` and `web/` (`ghcr.io/<owner>/psboot-site`, signed by the workflow that made it), called by the workflow that made one anew |

A platform's workflows do nothing in a pull request that leaves its directory, the crates it is built from, `psboot.rev` and themselves as they are.
The bundles are signed as `ps5.yml` and `asahi.yml` on main, and installed systems take no other: renaming one of these
files or the repository means moving each system by hand (psboot's release notes, from 0.2.0-pre.0).

`.github/apt.sh`, `baseline.sh`, `bump-pr.sh`, `changes.sh` and `rust.sh` are psboot's too (`.github/shared.sha256`).

## License

Apache-2.0, `ps5/payload/` GPL-3.0-or-later; each README names the rest.
