//! `setup [ROOT]`, which `psbootctl setup` hands on to the installer in the platform's psboot.efi: a root installed from
//! a distribution's packages made one that boots on this machine's kernel bundle (docs/bundle.md).
use crate::Res;
use bundle_format::other_init;
use psboot_rt::efivar;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The platform's own program for a system on its bundle (docs/bundle.md).
const HOOK: &str = "/var/lib/psboot/kernel/hook";
/// What starts the bundle's scripts under OpenRC, which takes no units from /run: each service's runlevel, none for one
/// that is off until somebody adds it, and script.
const OPENRC: [(&str, Option<&str>, &str); 3] = [
    ("psboot-kernel", Some("sysinit"), include_str!("../openrc/psboot-kernel")),
    ("psboot-kernel-good", Some("default"), include_str!("../openrc/psboot-kernel-good")),
    ("psboot-kernel-up", None, include_str!("../openrc/psboot-kernel-up")),
];

/// `kernel` puts the bundle in the root's /var. `force`: also in a system that would not take its modules along.
pub fn command(root: Option<&str>, force: bool, kernel: impl FnOnce() -> Res) -> Res {
    let at = Path::new(root.unwrap_or("/"));
    let (other, openrc) = (other_init(at, &[""; 0]), at.join("sbin/openrc-run").exists());
    let init = || {
        (other && !openrc).then(|| {
            "its init is neither systemd nor OpenRC, and would not take the bundle's modules: a service of yours that \
             runs /run/psboot-kernel/os.sh before udev, and one that runs /run/psboot-kernel/good.sh at the end, or \
             up.sh for updates too"
                .into()
        })
    };
    if let Some(why) = initramfs(at, other).or_else(init)
        && !force
    {
        return Err(format!("{}: {why} (--force: all the same)", at.display()));
    }
    kernel()?;
    if other && openrc {
        services(at).map_err(|e| format!("the bundle is in place, its OpenRC services are not: {e}"))?;
    }
    if other {
        println!("an entry without an initramfs gets none of the bundle's modules");
    }
    if let Some(how) = updates(at, other, openrc) {
        println!("nothing updates the bundle by itself here: {how}, once the system runs on it");
    }
    let uboot = || efivar::text("LoaderFirmwareInfo").is_some_and(|f| f.contains("U-Boot"));
    if root.is_some() && efivar::there() && !uboot() {
        println!("psboot starts that system without the bundle's kernel until `sudo psbootctl setup` ran in it once");
    }
    // In a root not booted yet it runs once that system is up.
    if root.is_some() { Ok(()) } else { hook(Path::new(HOOK)) }
}

/// What turns the bundle's daily update on in the system in `root`, where that is off and nothing else starts one: an
/// image's follows the image's own. `other`: its init is not systemd.
fn updates(root: &Path, other: bool, openrc: bool) -> Option<&'static str> {
    let there = |p: &str| fs::symlink_metadata(root.join(p)).is_ok();
    if ["sysroot/ostree", "sysroot/composefs", "ostree", "composefs"].into_iter().any(there) {
        return None;
    }
    let (on, how) = match (other, openrc) {
        (false, _) => (
            "etc/systemd/system/timers.target.wants/psboot-kernel-update.timer",
            "sudo systemctl enable --now psboot-kernel-update.timer",
        ),
        (true, true) => ("etc/runlevels/default/psboot-kernel-up", "rc-update add psboot-kernel-up default"),
        (true, false) => return None,
    };
    (!there(on)).then_some(how)
}

/// [`OPENRC`]'s in `root`; one that is there is not put in its runlevel again. The runlevel's link is first: a script
/// there without one is one that somebody turned off.
fn services(root: &Path) -> std::io::Result<()> {
    for (name, level, script) in OPENRC {
        let at = root.join("etc/init.d").join(name);
        if let Some(level) = level.filter(|_| !at.exists()) {
            let level = root.join("etc/runlevels").join(level);
            fs::create_dir_all(&level)?;
            match symlink(Path::new("/etc/init.d").join(name), level.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
        }
        fs::write(&at, script)?;
        fs::set_permissions(&at, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn hook(at: &Path) -> Res {
    if !at.is_file() {
        return Ok(());
    }
    const FAILED: &str = "the bundle is in place, what the platform adds is not";
    match Command::new(at).args(["setup", "/"]).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{FAILED}: {s}")),
        Err(e) => Err(format!("{FAILED}: {}: {e}", at.display())),
    }
}

/// Why a system's initramfs would not take the bundle's modules along, as far as `root` tells; `other`: its init is not
/// systemd.
fn initramfs(root: &Path, other: bool) -> Option<String> {
    let text = |p: &Path| fs::read_to_string(p).unwrap_or_default();
    // An assignment's last value in a shell configuration and the files of its .conf.d, read in the order of their names.
    let value = |file: &str, key: &str| {
        let file = root.join(file);
        let mut more = PathBuf::from(&file).into_os_string();
        more.push(".d");
        let mut parts: Vec<PathBuf> = fs::read_dir(more).into_iter().flatten().flatten().map(|e| e.path()).collect();
        parts.sort();
        let all: String = std::iter::once(file).chain(parts).map(|p| text(&p) + "\n").collect();
        all.lines().filter_map(|l| l.trim().strip_prefix(key)?.strip_prefix('=')).next_back().map(String::from)
    };
    let word = |s: &str, w: &str| s.split(|c: char| !c.is_alphanumeric() && c != '-').any(|x| x == w);
    if root.join("usr/bin/mkinitcpio").exists() {
        let hooks = value("etc/mkinitcpio.conf", "HOOKS").unwrap_or_default();
        if !hooks.is_empty() && !word(&hooks, "systemd") {
            if other {
                return Some(
                    "mkinitcpio's initramfs without systemd does not keep the /run by which a kernel bundle's modules \
                     reach the system: one made by dracut does"
                        .into(),
                );
            }
            return Some(
                "its initramfs does not start systemd, by which a kernel bundle's modules reach the system: HOOKS in \
                 /etc/mkinitcpio.conf with systemd in place of udev, then mkinitcpio -P"
                    .into(),
            );
        }
    }
    let has = |p: &str| root.join(p).exists();
    if has("usr/bin/booster") && !["usr/bin/mkinitcpio", "usr/bin/dracut"].into_iter().any(has) {
        return Some(
            "booster's initramfs has no shell, which copies a kernel bundle's modules: one made by dracut has".into(),
        );
    }
    if root.join("usr/share/initramfs-tools/init").exists() {
        let off = value("etc/initramfs-tools/initramfs.conf", "BUSYBOX").is_some_and(|v| word(&v, "n"));
        if off || !["usr/bin/busybox", "bin/busybox"].iter().any(|b| root.join(b).exists()) {
            return Some(
                "its initramfs has no busybox, which copies a kernel bundle's modules: the package busybox, BUSYBOX in \
                 /etc/initramfs-tools/initramfs.conf not n, then update-initramfs -u"
                    .into(),
            );
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_initramfs_that_takes_no_bundle() {
        let t = std::env::temp_dir().join(format!("psboot-setup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let put = |p: &str, d: &str| {
            fs::create_dir_all(t.join(p).parent().unwrap()).unwrap();
            fs::write(t.join(p), d).unwrap();
        };
        put("usr/lib/os-release", "ID=fedora\n");
        assert_eq!(initramfs(&t, false), None);
        put("usr/bin/booster", "");
        assert!(initramfs(&t, true).unwrap().contains("booster"));
        put("usr/bin/mkinitcpio", "");
        put("etc/mkinitcpio.conf", "#HOOKS=(base systemd)\nHOOKS=(base udev autodetect block filesystems fsck)\n");
        assert!(initramfs(&t, false).unwrap().contains("mkinitcpio -P"));
        assert!(initramfs(&t, true).unwrap().contains("dracut"));
        put("etc/mkinitcpio.conf.d/arch.conf", "HOOKS=(base systemd autodetect sd-vconsole block filesystems)");
        assert_eq!(initramfs(&t, false), None);
        put("usr/share/initramfs-tools/init", "");
        put("etc/initramfs-tools/initramfs.conf", "MODULES=most\nBUSYBOX=auto\n");
        assert!(initramfs(&t, false).unwrap().contains("busybox"));
        put("usr/bin/busybox", "");
        assert_eq!(initramfs(&t, false), None);
        put("etc/initramfs-tools/initramfs.conf", "BUSYBOX=n\n");
        assert!(initramfs(&t, false).is_some());
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn openrc_services() {
        let t = std::env::temp_dir().join(format!("psboot-setup-openrc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(t.join("etc/init.d")).unwrap();
        services(&t).unwrap();
        let link = t.join("etc/runlevels/sysinit/psboot-kernel");
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("/etc/init.d/psboot-kernel"));
        assert_eq!(fs::metadata(t.join("etc/init.d/psboot-kernel-up")).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(fs::symlink_metadata(t.join("etc/runlevels/default/psboot-kernel-up")).is_err(), "off");
        fs::remove_file(&link).unwrap();
        services(&t).unwrap();
        assert!(fs::symlink_metadata(&link).is_err(), "taken out of its runlevel by hand");
        // A link that could not be made, and one left over.
        let (good, level) = (t.join("etc/init.d/psboot-kernel-good"), t.join("etc/runlevels/default"));
        fs::remove_dir_all(&level).unwrap();
        fs::remove_file(&good).unwrap();
        fs::write(&level, "").unwrap();
        assert!(services(&t).is_err() && !good.exists());
        fs::remove_file(&level).unwrap();
        for _ in 0..2 {
            services(&t).unwrap();
            assert!(good.exists() && fs::symlink_metadata(level.join("psboot-kernel-good")).is_ok());
            fs::remove_file(&good).unwrap();
        }
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn who_is_told_of_updates() {
        let t = std::env::temp_dir().join(format!("psboot-setup-updates-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(&t).unwrap();
        assert!(updates(&t, false, false).unwrap().contains("systemctl enable"));
        assert!(updates(&t, true, true).unwrap().contains("rc-update add"));
        assert_eq!(updates(&t, true, false), None);
        for on in [
            "etc/systemd/system/timers.target.wants/psboot-kernel-update.timer",
            "etc/runlevels/default/psboot-kernel-up",
        ] {
            fs::create_dir_all(t.join(on).parent().unwrap()).unwrap();
            symlink("/nonexistent", t.join(on)).unwrap();
        }
        assert_eq!((updates(&t, false, false), updates(&t, true, true)), (None, None), "on already");
        fs::remove_dir_all(t.join("etc")).unwrap();
        fs::create_dir_all(t.join("sysroot/ostree")).unwrap();
        assert_eq!(updates(&t, false, false), None, "an image's");
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn the_platforms_hook() {
        let t = std::env::temp_dir().join(format!("psboot-setup-hook-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(&t).unwrap();
        let at = t.join("hook");
        assert_eq!(hook(&at), Ok(()), "a bundle without one");
        fs::write(&at, "#!/bin/sh\necho \"$*\" > \"${0%/*}/said\"\nexit 3\n").unwrap();
        fs::set_permissions(&at, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(hook(&at).unwrap_err().ends_with("exit status: 3"));
        assert_eq!(fs::read_to_string(t.join("said")).unwrap(), "setup /\n");
        fs::remove_dir_all(&t).unwrap();
    }
}
