//! The deployment the next boot starts, when it is not the running one (`bootc upgrade` staged one, or a
//! rollback is queued), as the booted OS finds it: from the entries, else from `bootc status --json`.
use psboot::bls::{self, Mounted};
use psboot::log;
use psboot_bootc_layout as bootc;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const SYSROOT: &str = "/sysroot";
/// Where bootc keeps things, relative to it.
const DEPLOY: &str = "ostree/deploy";
const IMAGES: &str = "composefs/images";
const OBJECTS: &str = "composefs/objects";

#[derive(Debug, PartialEq)]
pub enum Deployment {
    /// Its checkout, under /sysroot.
    Ostree(PathBuf),
    /// Its EROFS image's digest, in /sysroot/composefs.
    Composefs(String),
}

impl Deployment {
    /// Its name in a list of deployments: `<stateroot>/<checksum>.<serial>`, or the digest.
    pub fn id(&self) -> Option<String> {
        match self {
            Deployment::Ostree(p) => {
                let name = |p: &Path| p.file_name()?.to_str().map(String::from);
                Some(format!("{}/{}", name(p.parent()?.parent()?)?, name(p)?))
            }
            Deployment::Composefs(v) => Some(v.clone()),
        }
    }

    /// What an entry's `options` boot: the checkout its ostree= links to under `sysroot`, or its composefs= digest.
    pub fn booted_by(options: &str, sysroot: &Path) -> Option<Deployment> {
        match bootc::Deployment::of(options)? {
            bootc::Deployment::Ostree(link) => Some(Deployment::Ostree(checkout(sysroot, &link)?)),
            bootc::Deployment::Composefs(v) => composefs(&v),
        }
    }

    pub fn named(id: &str) -> Option<Deployment> {
        match id.split_once('/') {
            Some((stateroot, name)) => ostree(stateroot, name),
            None => composefs(id),
        }
    }

    pub fn there(&self) -> bool {
        match self {
            Deployment::Ostree(p) => p.is_dir(),
            Deployment::Composefs(v) => Path::new(SYSROOT).join(IMAGES).join(v).is_file(),
        }
    }
}

/// The deployment `bootc status --json` (`status`) says the next boot starts. A finalized composefs deployment
/// is still staged there, with a rollback queued.
fn pick(status: &Value) -> Option<Deployment> {
    let s = &status["status"];
    let staged = &s["staged"];
    if staged.is_object() {
        (staged["downloadOnly"] != true).then(|| deployment(staged))?
    } else if s["rollbackQueued"] == true {
        deployment(&s["rollback"])
    } else {
        None
    }
}

/// What the default entry on the root `top` boots, and whether that is the running deployment (its root is `root`,
/// its command line `cmdline`). None with no entry of a deployment to go by. The default entry is bootc's: the
/// first in psboot's order, whatever psboot.entry= or a saved default pick.
fn by_entries(top: &Path, sysroot: &Path, root: &Path, cmdline: &str) -> Option<(Deployment, bool)> {
    let options = Mounted(top).entries().first()?.1.options.join(" ");
    let d = Deployment::booted_by(&options, sysroot)?;
    let running = match &d {
        Deployment::Ostree(p) => {
            let id = |p: &Path| fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
            id(p).is_some() && id(p) == id(root)
        }
        Deployment::Composefs(v) => bootc::Deployment::of(cmdline) == Some(bootc::Deployment::Composefs(v.clone())),
    };
    Some((d, running))
}

/// [`by_entries`] of this system: bootc's entries are in ostree's /boot, or on composefs' ESP mounted there. An
/// ostree root may be a composefs mount, not the checkout itself: bootc status then says which one is booted.
pub fn default_entry() -> Option<(Deployment, bool)> {
    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let (d, running) = by_entries(Path::new("/"), Path::new("/sysroot"), Path::new("/"), &cmdline)?;
    let booted = || status().and_then(|s| deployment(&s["status"]["booted"]));
    let running = running || matches!(d, Deployment::Ostree(_)) && booted().as_ref() == Some(&d);
    Some((d, running))
}

/// The checkout an `ostree=` link under `sysroot` leads to: None unless that is a deployment,
/// `ostree/deploy/<stateroot>/deploy/<name>` under `sysroot`.
fn checkout(sysroot: &Path, link: &str) -> Option<PathBuf> {
    let real = fs::canonicalize(sysroot.join(link.trim_start_matches('/'))).ok()?;
    let deploy = fs::canonicalize(sysroot.join(DEPLOY)).ok()?;
    let parts: Vec<_> = real.strip_prefix(deploy).ok()?.iter().collect();
    matches!(parts[..], [_, d, _] if d == "deploy").then_some(real)
}

fn composefs(verity: &str) -> Option<Deployment> {
    let hex = !verity.is_empty() && verity.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| Deployment::Composefs(verity.into()))
}

/// A stateroot's or a deployment's name: one that leads to no other directory.
fn plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains('/')
}

/// A stateroot's deployment `<checksum>.<serial>`; None when a name would lead elsewhere.
fn ostree(stateroot: &str, name: &str) -> Option<Deployment> {
    let (sum, serial) = name.rsplit_once('.')?;
    let ok = plain(stateroot) && composefs(sum).is_some() && serial.parse::<u32>().is_ok();
    ok.then(|| Deployment::Ostree(Path::new(SYSROOT).join(DEPLOY).join(stateroot).join("deploy").join(name)))
}

fn deployment(entry: &Value) -> Option<Deployment> {
    let o = &entry["ostree"];
    if let (Some(root), Some(sum), Some(serial)) =
        (o["stateroot"].as_str(), o["checksum"].as_str(), o["deploySerial"].as_u64())
    {
        return ostree(root, &format!("{sum}.{serial}"));
    }
    composefs(entry["composefs"]["verity"].as_str()?)
}

/// The next deployment's root while it lives: a composefs image is mounted (its metadata, then an overlay with
/// the objects as its data) and unmounted when dropped.
pub struct Next {
    pub deployment: Deployment,
    pub root: PathBuf,
    mounts: Vec<PathBuf>,
}

impl Drop for Next {
    fn drop(&mut self) {
        for m in self.mounts.iter().rev() {
            let _ = Command::new("umount").arg(m).status();
        }
    }
}

fn mount(args: &[&str], at: &Path) -> bool {
    let _ = fs::create_dir_all(at);
    Command::new("mount").args(args).arg(at).status().is_ok_and(|s| s.success())
}

/// The deployment the next boot starts, when it is not the running one: the one the default entry boots once
/// finalizing wrote the entries, else the one bootc status names. A composefs one is mounted under `at`.
pub fn find(at: &Path) -> Option<Next> {
    let d = match default_entry() {
        Some((_, true)) => return None,
        Some((d, false)) => d,
        None => pick(&status()?)?,
    };
    open(d, at)
}

fn status() -> Option<Value> {
    let out = Command::new("bootc").args(["status", "--json"]).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

/// A deployment's root: an ostree checkout as it is, a composefs image mounted under `at` (`meta` and `root`).
fn open(deployment: Deployment, at: &Path) -> Option<Next> {
    match &deployment {
        Deployment::Ostree(root) => {
            let root = root.clone();
            root.is_dir().then_some(Next { deployment, root, mounts: vec![] })
        }
        Deployment::Composefs(d) => {
            let image = Path::new(SYSROOT).join(IMAGES).join(d).to_string_lossy().into_owned();
            let (meta, root) = (at.join("meta"), at.join("root"));
            let mut next = Next { deployment, root: root.clone(), mounts: vec![] };
            if !mount(&["-t", "erofs", "-o", "ro,loop", &image], &meta) {
                log!("{image}: not mounted");
                return None;
            }
            next.mounts.push(meta.clone());
            let objects = Path::new(SYSROOT).join(OBJECTS);
            let lower = format!("lowerdir={}::{}", meta.display(), objects.display());
            let o = format!("ro,{lower},metacopy=on,redirect_dir=on");
            if !mount(&["-t", "overlay", "overlay", "-o", &o], &root) {
                log!("{image}: overlay not mounted");
                return None;
            }
            next.mounts.push(root);
            Some(next)
        }
    }
}

/// An entry of a root's, in boot order: psboot's id, systemd-boot's, and whether it is out of tries.
pub type Listed = (String, String, bool);

/// The entry bootc would roll back to, of a root's in boot order: the first that has tries left and is not the
/// default one, which is the one `want` names as psboot.entry= does, else the first.
pub fn previous<'a>(list: &'a [Listed], want: Option<&str>) -> Option<&'a str> {
    let default = want.and_then(|w| list.iter().position(|(id, name, _)| bls::named(id, name, w))).unwrap_or(0);
    list.iter().enumerate().find(|(n, e)| *n != default && !e.2).map(|(_, e)| e.0.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which() {
        let pick = |s: &str| super::pick(&serde_json::from_str(s).unwrap());
        let ostree = r#"{"ostree": {"stateroot": "default", "checksum": "ab12", "deploySerial": 0}}"#;
        let o = r#""ostree": {"stateroot": "default", "checksum": "ab12", "deploySerial": 0}"#;
        let s = format!(r#"{{"status": {{"staged": {ostree}, "booted": {{}}}}}}"#);
        assert_eq!(pick(&s), Some(Deployment::Ostree("/sysroot/ostree/deploy/default/deploy/ab12.0".into())));
        let s = format!(r#"{{"status": {{"staged": {{"downloadOnly": true, {o}}}}}}}"#);
        assert_eq!(pick(&s), None);
        let cfs = r#"{"composefs": {"verity": "c0ffee"}}"#;
        let s = format!(r#"{{"status": {{"staged": null, "rollback": {cfs}, "rollbackQueued": true}}}}"#);
        assert_eq!(pick(&s), Some(Deployment::Composefs("c0ffee".into())));
        assert_eq!(pick(r#"{"status": {"staged": {"composefs": {"verity": "../x"}}}}"#), None);
        for (root, sum) in [("../..", "ab12"), ("default", "../../../etc"), ("", "ab12"), ("a/b", "ab12")] {
            let o = format!(r#"{{"ostree": {{"stateroot": "{root}", "checksum": "{sum}", "deploySerial": 0}}}}"#);
            assert_eq!(pick(&format!(r#"{{"status": {{"staged": {o}}}}}"#)), None, "{root} {sum}");
        }
        assert_eq!(pick(&format!(r#"{{"status": {{"booted": {cfs}}}}}"#)), None);
        let s = format!(
            r#"{{"status": {{"staged": {cfs}, "rollback": {{"composefs": {{"verity": "0ld"}}}}, "rollbackQueued": true}}}}"#
        );
        assert_eq!(pick(&s), Some(Deployment::Composefs("c0ffee".into())), "finalized");
        for id in ["default/ab12.0", "c0ffee"] {
            assert_eq!(Deployment::named(id).and_then(|d| d.id()).as_deref(), Some(id));
        }
        assert_eq!(Deployment::named("../ab12.0"), None);
    }

    #[test]
    fn default_entry() {
        let t = std::env::temp_dir().join(format!("psboot-ps5-next-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let (dir, sysroot) = (t.join("boot/loader/entries"), t.join("sysroot"));
        let (old, new) = (sysroot.join("ostree/deploy/d/deploy/a.0"), sysroot.join("ostree/deploy/d/deploy/b.0"));
        for d in [&dir, &old, &new] {
            fs::create_dir_all(d).unwrap();
        }
        fs::create_dir_all(sysroot.join("ostree/boot.1/d/k")).unwrap();
        std::os::unix::fs::symlink("../../../deploy/d/deploy/b.0", sysroot.join("ostree/boot.1/d/k/0")).unwrap();
        let entry = |name: &str, text: &str| fs::write(dir.join(name), format!("linux /vmlinuz\n{text}")).unwrap();
        entry("ostree-2.conf", "version 2\noptions rw ostree=/ostree/boot.1/d/k/0\n");
        entry("ostree-1.conf", "version 1\noptions rw ostree=/ostree/boot.1/d/k/1\n");
        let new = Deployment::Ostree(fs::canonicalize(&new).unwrap());
        assert_eq!(by_entries(&t, &sysroot, &old, ""), Some((new, false)));
        assert!(by_entries(&t, &sysroot, &sysroot.join("ostree/deploy/d/deploy/b.0"), "").unwrap().1, "running");
        fs::create_dir_all(sysroot.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink("../../../../elsewhere", sysroot.join("ostree/boot.1/d/k/2")).unwrap();
        entry("ostree-3.conf", "version 3\noptions rw ostree=/ostree/boot.1/d/k/2\n");
        assert_eq!(by_entries(&t, &sysroot, &old, ""), None, "a link out of the deployments");
        fs::remove_file(dir.join("ostree-3.conf")).unwrap();
        entry("ostree-2+0-3.conf", "version 2\noptions rw composefs=bad\n");
        fs::remove_file(dir.join("ostree-2.conf")).unwrap();
        assert_eq!(by_entries(&t, &sysroot, &old, ""), None, "no tries left: last, and ostree-1's link leads nowhere");
        fs::remove_file(dir.join("ostree-2+0-3.conf")).unwrap();

        entry("ostree-2.conf", "version 3\noptions rw composefs.digest=v1-sha512-12:c0ffee\n");
        let cfs = Deployment::Composefs("c0ffee".into());
        let running = "root=x composefs.digest=v1-sha512-12:0ld";
        assert_eq!(by_entries(&t, &sysroot, &old, running), Some((cfs, false)));
        assert!(by_entries(&t, &sysroot, &old, "composefs=c0ffee").unwrap().1);
        assert_eq!(by_entries(&t.join("none"), &sysroot, &old, running), None);
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn rollback_boots_the_first_entry_that_is_not_the_default_and_has_not_failed() {
        let e = |id: &str, failed| (id.to_string(), format!("{id}.conf"), failed);
        let list = [e("new", false), e("old", false), e("older", false)];
        assert_eq!(previous(&list, None), Some("old"), "the default one is skipped");
        assert_eq!(previous(&list, Some("old")), Some("new"), "psboot.entry= names the default one");
        assert_eq!(previous(&list, Some("OLD.conf")), Some("new"), "by systemd-boot's id, too");
        assert_eq!(previous(&list, Some("gone")), Some("old"), "no such entry: psboot boots the first");
        let list = [e("new", false), e("old", true), e("older", false)];
        assert_eq!(previous(&list, None), Some("older"), "a failed one is skipped");
        assert_eq!(previous(&list[..2], None), None, "none left");
        assert_eq!(previous(&list[..1], None), None);
        assert_eq!(previous(&[], None), None);
    }
}
