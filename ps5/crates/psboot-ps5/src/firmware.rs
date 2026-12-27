//! What the loader put into the initramfs, for a system on the platform kernel's bundle: Linux cannot read /data. The
//! firmware is kept in its /var; the pairings go on in memory. The Viola GPU firmware goes on to amdgpu too.
use ps5_platform::VIOLA_FIRMWARE;
use ps5_platform::pci;
use psboot::cpio::{self, DIR, Entry, FILE};
use psboot::disk::{mount_at, node, remount_rw_at, umount};
use psboot::{Boot, Plugin, log};
use psboot_bootc_layout::composefs;
use psboot_formats::kernel_bundle;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const IW620: &str = "nxp/pcieuartiw620_combo_v1.bin";

/// Where the root is mounted when the entries came from another file system (composefs: the ESP).
const ROOT_C: &std::ffi::CStr = c"/run/psboot-ps5-root";
const ROOT: &str = crate::text(ROOT_C);
/// In /run, the handed pairings for an OS on the platform kernel's bundle: `psboot-ps5 import-pairings` imports them, a
/// warm reboot hands them to the next psboot.
pub const HANDED_ON: &str = "psboot-ps5/ps5-bt-sync.json";
/// A unit by which a kernel bundle is the PS5's.
const BUNDLE_UNIT: &str = "ps5-warm-reboot.service";

/// The deployment's /var ([`psboot_bootc_layout::var`]) with the platform kernel's bundle, on the root, or for composefs
/// on the one `root=` names when the entries came from the ESP. Found once per boot: the plugins that keep files share it.
pub fn var(options: &[String]) -> Option<PathBuf> {
    static VAR: OnceLock<Option<PathBuf>> = OnceLock::new();
    let find = || {
        var_on(Path::new(psboot::MNT), options, || {
            let dev = options.iter().find_map(|a| a.strip_prefix("root=")).and_then(node)?;
            fs::create_dir_all(ROOT).ok()?;
            mount_at(&dev, ROOT, 0).map_err(|e| log!("{}: {e}", dev.display())).ok()?;
            Some(ROOT.into())
        })
    };
    VAR.get_or_init(find).clone()
}

/// Whether `var` has the platform kernel's bundle, which takes what stage-1 passes on ([`for_bundle`]).
fn has_bundle(var: &Path) -> bool {
    let units = fs::read_to_string(var.join(kernel_bundle::DIR).join(kernel_bundle::UNITS));
    units.is_ok_and(|u| u.lines().any(|l| l == BUNDLE_UNIT))
}

/// On the root `top`, else composefs' on the one `root` mounts; only one with the platform kernel's bundle.
fn var_on(top: &Path, options: &[String], root: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    let var = psboot_bootc_layout::var(options)?;
    let there = |r: &Path| Some(r.join(&var)).filter(|v| has_bundle(v));
    there(top).or_else(|| there(&composefs(options).then(root)??))
}

/// `v` writable: /mnt is mounted read-only, the root on its own read-write.
fn writable(v: &Path) -> bool {
    !v.starts_with(psboot::MNT) || remount_rw_at(psboot::MNT_C)
}

/// dir, symlinks resolved, is in var: the OS's users can put symlinks in /var.
fn inside(var: &Path, dir: &Path) -> io::Result<()> {
    let existing = dir.ancestors().find(|d| d.exists()).unwrap_or(dir);
    match fs::canonicalize(existing)?.starts_with(fs::canonicalize(var)?) {
        true => Ok(()),
        false => Err(io::Error::other(format!("{} is not in {}", dir.display(), var.display()))),
    }
}

/// from to the file to under var, neither through a symlink nor out of var. It goes through `<to>.new`: after a
/// power cut the old file or the new one is there.
pub fn copy(var: &Path, mut from: impl io::Read, to: &Path, mode: u32) -> io::Result<()> {
    let dir = to.parent().unwrap();
    inside(var, dir)?;
    fs::create_dir_all(dir)?;
    inside(var, dir)?;
    if fs::symlink_metadata(to).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(io::Error::from_raw_os_error(libc::ELOOP));
    }
    let mut new = to.as_os_str().to_owned();
    new.push(".new");
    let new = PathBuf::from(new);
    let _ = fs::remove_file(&new);
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true).mode(mode).custom_flags(libc::O_NOFOLLOW);
    let written = o.open(&new).and_then(|mut out| {
        io::copy(&mut from, &mut out)?;
        out.set_permissions(fs::Permissions::from_mode(mode))?;
        out.sync_all()
    });
    if let Err(e) = written.and_then(|()| fs::rename(&new, to)) {
        let _ = fs::remove_file(&new);
        return Err(e);
    }
    File::open(dir)?.sync_all()
}

pub fn same(a: &Path, b: &Path) -> bool {
    matches!((fs::read(a), fs::read(b)), (Ok(x), Ok(y)) if x == y)
}

pub fn keep(var: Option<&Path>, what: &str, from: &Path, to: &str, mode: u32) {
    let kept = |v: &Path| writable(v) && File::open(from).and_then(|f| copy(v, f, &v.join(to), mode)).is_ok();
    log!("{} {what} in /var", if var.is_some_and(kept) { "kept" } else { "could not keep" });
}

fn is_pro() -> bool {
    let dir = crate::test_hook("PSBOOT_PS5_PCI").unwrap_or_else(|| pci::DEVICES.into());
    pci::find(dir, |d| pci::is(d, pci::AMD, &pci::VIOLA)).is_some()
}

fn has_viola(dir: &Path, like: Option<&Path>) -> bool {
    VIOLA_FIRMWARE.iter().all(|n| {
        let f = dir.join(format!("viola_{n}.bin"));
        f.metadata().is_ok_and(|m| m.len() > 0) && like.is_none_or(|l| same(&f, &l.join(format!("viola_{n}.bin"))))
    })
}

/// `entries` as a cpio archive, then `initrd`, as `out` (made with `mode`): the kernel unpacks both.
pub fn in_front<'a>(
    entries: impl IntoIterator<Item = Entry<'a>>,
    initrd: &Path,
    out: &Path,
    mode: u32,
) -> io::Result<()> {
    let archive = cpio::write(entries)?;
    let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(mode).open(out)?;
    f.write_all(&archive)?;
    io::copy(&mut File::open(initrd)?, &mut f).map(drop)
}

fn viola_initrd(fw: &Path, initrd: &Path, out: &Path) -> io::Result<()> {
    let file = |n: &&str| {
        let name = format!("viola_{n}.bin");
        Ok((format!("usr/lib/firmware/amdgpu/{name}"), 0o644, fs::read(fw.join(&name))?))
    };
    files_in_front(&VIOLA_FIRMWARE.iter().map(file).collect::<io::Result<Vec<_>>>()?, initrd, out)
}

/// `files` (path in the initramfs, mode and contents), then `initrd`, as `out`.
fn files_in_front(files: &[(String, u32, Vec<u8>)], initrd: &Path, out: &Path) -> io::Result<()> {
    let mut entries: Vec<Entry> = vec![];
    for (path, mode, data) in files {
        for dir in path.match_indices('/').map(|(i, _)| &path[..i]) {
            if !entries.iter().any(|e| e.name == dir) {
                entries.push(Entry::new(dir, DIR | 0o755, &[]));
            }
        }
        entries.push(Entry::new(path, FILE | mode, data));
    }
    in_front(entries, initrd, out, 0o600)
}

/// On a PS5 Pro, the initrd with the Viola GPU firmware in front: amdgpu loads it
/// from the initramfs. /var keeps a copy for warm reboots.
pub fn viola(var: Option<&Path>, initrd: &Path) -> Option<PathBuf> {
    if !is_pro() {
        return None;
    }
    let fw = Path::new("/lib/firmware/amdgpu");
    let kept = var.map(|v| (v, v.join("lib/psboot-ps5/firmware/amdgpu")));
    let src = if has_viola(fw, None) {
        if let Some((v, k)) = kept.as_ref().filter(|(_, k)| !has_viola(k, Some(fw))) {
            let ok = writable(k)
                && VIOLA_FIRMWARE.iter().all(|n| {
                    let name = format!("viola_{n}.bin");
                    File::open(fw.join(&name)).and_then(|f| copy(v, f, &k.join(&name), 0o644)).is_ok()
                });
            log!("{} the Viola GPU firmware in /var", if ok { "kept" } else { "could not keep" });
        }
        Some(fw.to_path_buf())
    } else {
        kept.map(|(_, k)| k).filter(|k| has_viola(k, None))
    };
    let Some(fw) = src else {
        log!("PS5 Pro without the Viola GPU firmware; amdgpu uses the Cyan Skillfish one");
        return None;
    };
    match viola_initrd(&fw, initrd, Path::new("/initrd.img")) {
        Ok(()) => {
            log!("passing the Viola GPU firmware to amdgpu");
            Some("/initrd.img".into())
        }
        Err(e) => {
            log!("could not pass the Viola GPU firmware to amdgpu: {e}");
            None
        }
    }
}

pub fn keep_wifi(var: Option<&Path>) {
    let iw = Path::new("/lib/firmware").join(IW620);
    let to = format!("lib/psboot-ps5/firmware/{IW620}");
    if iw.metadata().is_ok_and(|m| m.len() > 0) && var.is_some_and(|v| !same(&iw, &v.join(&to))) {
        keep(var, "the Wi-Fi firmware", &iw, &to, 0o644);
    }
}

/// Where the platform kernel's bundle has its files in the initramfs (psboot's initrd.sh): firmware/ for the kernel, run/
/// for the OS's /run.
const BUNDLE_FILES: &str = "usr/lib/psboot-kernel";

/// Where the bundle's firmware is in an OS on it.
pub const BUNDLE_FIRMWARE: &str = "/run/psboot-kernel/firmware";

/// Whether `kernel` is a bundle's, which psboot put in place of the entry's: also a system's without a /var that stage-1
/// knows (a distribution's live image, its package-based install).
fn of_bundle(kernel: &Path) -> bool {
    kernel.starts_with("/tmp/psboot/bundle")
}

/// For an OS on the platform kernel's bundle, the initrd with the IW620 firmware, the first of `firmware` there is, and
/// the handed pairings in front: the bundle has what an image's units do with them. The pairings are in memory only,
/// never in the OS's /var.
fn for_bundle(firmware: &[PathBuf], handed: Option<&[u8]>, initrd: &Path, out: &Path) -> Option<PathBuf> {
    let fw = firmware.iter().find_map(|d| fs::read(d.join(IW620)).ok().filter(|d| !d.is_empty()));
    let fw = fw.map(|d| (format!("{BUNDLE_FILES}/firmware/{IW620}"), 0o644, d));
    let pairings = handed.and_then(bt_sync).map(|d| (format!("{BUNDLE_FILES}/run/{HANDED_ON}"), 0o600, d));
    let files: Vec<_> = fw.into_iter().chain(pairings).collect();
    if files.is_empty() {
        return None;
    }
    match files_in_front(&files, initrd, out) {
        Ok(()) => Some(out.into()),
        Err(e) => {
            log!("could not pass the Wi-Fi firmware and the Bluetooth pairings on: {e}");
            None
        }
    }
}

/// ps5-bt-sync.json as ps5-linux-loader writes it, with a connection.json's pairings and never its Wi-Fi
/// networks; None without pairings.
pub fn bt_sync(connection: &[u8]) -> Option<Vec<u8>> {
    let j: serde_json::Value = serde_json::from_slice(connection).ok()?;
    let devices = j.get("devices")?.as_array().filter(|d| !d.is_empty())?;
    let v = serde_json::json!({ "version": 2, "adapter": null, "devices": devices, "skipped": 0 });
    let mut out = serde_json::to_vec(&v).ok()?;
    out.push(b'\n');
    Some(out)
}

/// Passes on what the loader handed over, last of the plugins that keep files: it unmounts the root it mounted for them.
/// kexec unmounts only /mnt.
pub struct Handed;

impl Plugin for Handed {
    fn name(&self) -> &'static str {
        "ps5-handed"
    }

    fn prepare(&self, b: &mut Boot) {
        let var = var(&b.options);
        let var = var.as_deref();
        let handed = fs::read(Path::new("/").join(ps5_platform::root::CONNECTION)).ok();
        if let Some(i) = viola(var, &b.initrd) {
            b.initrd = i;
        }
        keep_wifi(var);
        if of_bundle(&b.kernel) || var.is_some() {
            let kept = var.map(|v| v.join("lib/psboot-ps5/firmware"));
            let firmware: Vec<_> = [PathBuf::from("/lib/firmware")].into_iter().chain(kept).collect();
            if let Some(i) = for_bundle(&firmware, handed.as_deref(), &b.initrd, Path::new("/initrd-bundle.img")) {
                b.initrd = i;
            }
        }
        umount(ROOT_C);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn var_found() {
        let t = std::env::temp_dir().join(format!("psboot-ps5-var-{}", std::process::id()));
        let (ostree, cfs, other) = (t.join("ostree"), t.join("cfs"), t.join("other"));
        for v in [ostree.join("ostree/deploy/bazzite/var"), cfs.join("state/os/default/var")] {
            let units = v.join(kernel_bundle::DIR).join(kernel_bundle::UNITS);
            fs::create_dir_all(units.parent().unwrap()).unwrap();
            fs::write(units, BUNDLE_UNIT).unwrap();
        }
        // These have no bundle.
        fs::create_dir_all(ostree.join("ostree/deploy/fedora/var")).unwrap();
        fs::create_dir_all(other.join("state/os/default/var/lib/psboot-ps5")).unwrap();
        let cases = [
            "root=x ostree=/ostree/boot.1/bazzite/ab/0 rw",
            "ostree=/ostree/boot.1/fedora/cd/0",
            "ostree=/ostree/boot.1/gone/ef/0",
            "ostree=/ostree/boot.1",
            "ostree=/elsewhere/x",
            "rw composefs=c0ffee",
            "composefs.digest=v1-sha512-12:c0ffee",
            "root=x rw",
            "",
        ];
        let mut found = vec![];
        for (name, top) in [("ostree", &ostree), ("cfs", &cfs), ("none", &other.join("none"))] {
            for (with, root) in [("other", Some(other.clone())), ("cfs", Some(cfs.clone())), ("-", None)] {
                for (i, c) in cases.iter().enumerate() {
                    let o: Vec<String> = c.split_whitespace().map(String::from).collect();
                    found.extend(var_on(top, &o, || root.clone()).map(|v| (name, with, i, v)));
                }
            }
        }
        let bazzite = ostree.join("ostree/deploy/bazzite/var");
        let state = |r: &Path| r.join("state/os/default/var");
        let want = [
            ("ostree", "other", 0, bazzite.clone()),
            ("ostree", "cfs", 0, bazzite.clone()),
            ("ostree", "cfs", 5, state(&cfs)),
            ("ostree", "cfs", 6, state(&cfs)),
            ("ostree", "-", 0, bazzite),
            ("cfs", "other", 5, state(&cfs)),
            ("cfs", "other", 6, state(&cfs)),
            ("cfs", "cfs", 5, state(&cfs)),
            ("cfs", "cfs", 6, state(&cfs)),
            ("cfs", "-", 5, state(&cfs)),
            ("cfs", "-", 6, state(&cfs)),
            ("none", "cfs", 5, state(&cfs)),
            ("none", "cfs", 6, state(&cfs)),
        ];
        assert_eq!(found, want);
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn copy_stays_in_var() {
        let t = std::env::temp_dir().join(format!("psboot-ps5-copy-{}", std::process::id()));
        let (var, out) = (t.join("var"), t.join("out"));
        fs::create_dir_all(var.join("lib")).unwrap();
        fs::create_dir_all(&out).unwrap();
        let from = b"x".as_slice();
        copy(&var, from, &var.join("lib/psboot-ps5/a/kept"), 0o600).unwrap();
        assert_eq!(fs::read_to_string(var.join("lib/psboot-ps5/a/kept")).unwrap(), "x");
        fs::set_permissions(var.join("lib/psboot-ps5/a/kept"), fs::Permissions::from_mode(0o644)).unwrap();
        copy(&var, from, &var.join("lib/psboot-ps5/a/kept"), 0o600).unwrap();
        let mode = fs::metadata(var.join("lib/psboot-ps5/a/kept")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "an existing file readable by all");
        // Not in place: the old file stays whole for whoever has it open.
        fs::hard_link(var.join("lib/psboot-ps5/a/kept"), t.join("old")).unwrap();
        symlink(out.join("new-target"), var.join("lib/psboot-ps5/a/kept.new")).unwrap();
        copy(&var, b"yz".as_slice(), &var.join("lib/psboot-ps5/a/kept"), 0o600).unwrap();
        assert_eq!(fs::read_to_string(var.join("lib/psboot-ps5/a/kept")).unwrap(), "yz");
        assert_eq!(fs::read_to_string(t.join("old")).unwrap(), "x");
        assert!(!out.join("new-target").exists() && !var.join("lib/psboot-ps5/a/kept.new").exists());
        symlink(&out, var.join("lib/out")).unwrap();
        assert!(copy(&var, from, &var.join("lib/out/new/kept"), 0o600).is_err());
        assert!(!out.join("new").exists());
        symlink(out.join("target"), var.join("lib/link")).unwrap();
        assert!(copy(&var, from, &var.join("lib/link"), 0o600).is_err());
        assert!(!out.join("target").exists());
        fs::remove_dir_all(&t).unwrap();
    }

    /// A firmware directory with every Viola file, each holding its own name, and an initrd.
    fn viola_dir(t: &Path) -> (PathBuf, PathBuf) {
        let fw = t.join("amdgpu");
        fs::create_dir_all(&fw).unwrap();
        for n in VIOLA_FIRMWARE {
            fs::write(fw.join(format!("viola_{n}.bin")), format!("firmware {n}")).unwrap();
        }
        fs::write(t.join("initrd"), b"\x28\xb5\x2f\xfd compressed").unwrap();
        (fw, t.join("initrd"))
    }

    #[test]
    fn viola_in_front() {
        let t = std::env::temp_dir().join(format!("psboot-ps5-viola-{}", std::process::id()));
        let (fw, initrd) = viola_dir(&t);
        viola_initrd(&fw, &initrd, &t.join("out")).unwrap();
        let got = fs::read(t.join("out")).unwrap();
        let archive = got.strip_suffix(&fs::read(&initrd).unwrap()[..]).unwrap();
        assert_eq!(archive.len() % 4, 0);
        let entries = cpio::read(archive).unwrap();
        let got: Vec<_> = entries.iter().map(|e| (e.name.to_string(), e.mode, e.data.to_vec())).collect();
        let dirs = ["usr", "usr/lib", "usr/lib/firmware", "usr/lib/firmware/amdgpu"];
        let mut want: Vec<_> = dirs.iter().map(|d| (d.to_string(), DIR | 0o755, vec![])).collect();
        for n in VIOLA_FIRMWARE {
            let file = format!("usr/lib/firmware/amdgpu/viola_{n}.bin");
            want.push((file, FILE | 0o644, format!("firmware {n}").into_bytes()));
        }
        assert_eq!(got, want);
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn passed_on_to_the_bundle() {
        let t = std::env::temp_dir().join(format!("psboot-ps5-wifi-{}", std::process::id()));
        let (var, initrd, out) = (t.join("var"), t.join("initrd"), t.join("out"));
        let kept = var.join("lib/psboot-ps5/firmware").join(IW620);
        fs::create_dir_all(kept.parent().unwrap()).unwrap();
        fs::write(&kept, "iw620").unwrap();
        fs::write(&initrd, "rest").unwrap();
        let handed = Some(HANDED.as_bytes());
        assert!(!has_bundle(&var));
        let units = var.join(kernel_bundle::DIR).join(kernel_bundle::UNITS);
        fs::create_dir_all(units.parent().unwrap()).unwrap();
        fs::write(&units, "psboot-kernel.service\n").unwrap();
        assert!(!has_bundle(&var), "a bundle without the PS5's units");
        fs::write(&units, format!("psboot-kernel.service\n{BUNDLE_UNIT}\n")).unwrap();
        assert!(has_bundle(&var) && of_bundle(Path::new("/tmp/psboot/bundle/vmlinuz")));
        // Stage-1's own first, which this one has not.
        let firmware = [t.join("own"), var.join("lib/psboot-ps5/firmware")];
        assert_eq!(for_bundle(&firmware, handed, &initrd, &out), Some(out.clone()));
        let got = fs::read(&out).unwrap();
        let entries = cpio::read(got.strip_suffix(b"rest").unwrap()).unwrap();
        let got: Vec<_> = entries.iter().map(|e| (e.name, e.mode)).collect();
        let (fw, run) = (format!("{BUNDLE_FILES}/firmware"), format!("{BUNDLE_FILES}/run"));
        let (fw_dir, iw) = (format!("{fw}/nxp"), format!("{fw}/{IW620}"));
        let (run_dir, json) = (format!("{run}/psboot-ps5"), format!("{run}/{HANDED_ON}"));
        let dir = |n| (n, DIR | 0o755);
        let mut want: Vec<_> = ["usr", "usr/lib", BUNDLE_FILES, &fw, &fw_dir].map(dir).into();
        want.extend([(iw.as_str(), FILE | 0o644), dir(&run), dir(&run_dir), (&json, FILE | 0o600)]);
        assert_eq!(got, want);
        assert_eq!((entries[5].data, entries[8].data), (&b"iw620"[..], &bt_sync(HANDED.as_bytes()).unwrap()[..]));
        assert_eq!(files(&var).len(), 2, "no pairings in /var");
        fs::remove_file(&kept).unwrap();
        assert_eq!(for_bundle(&firmware, None, &initrd, &out), None, "nothing to pass on");
        fs::remove_dir_all(&t).unwrap();
    }

    const HANDED: &str = r#"{"version":2,"devices":[{"peer":"A0:5A:5E:01:02:03","name":"Wireless Controller","type":4,"class":9480,"key":"00112233445566778899AABBCCDDEEFF"}],"networks":[{"ssid":"Home","psk":"secret passphrase"}]}"#;

    /// Every file under `dir`, with its contents.
    fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = vec![];
        for e in fs::read_dir(dir).unwrap().flatten() {
            match e.file_type().unwrap().is_dir() {
                true => out.extend(files(&e.path())),
                false => out.push((e.path(), fs::read(e.path()).unwrap())),
            }
        }
        out
    }
}
