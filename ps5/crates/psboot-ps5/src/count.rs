//! Boot counting, as systemd-boot does it, for a deployment not blessed yet: before a reboot its entry gets tries
//! (`x+3.conf`), psboot takes one off at each boot (`x+2-1.conf`) and boots another entry first once none are
//! left, and `psbootctl bless good` (psboot-bless.service), after boot-complete.target, takes the counter off.
//! systemd-bless-boot can't: it leaves kexec boots alone, and ostree's entries are on the root, not an ESP.
use crate::next::{self, Deployment, Next};
use crate::opt;
use bundle_format::{DIR, NATIVE, PREVIOUS, UNITS, configs, native, words};
use psboot::bls::{Entry, Mounted};
use psboot::log;
use psboot_formats::bls::good;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The tries without a number set.
const TRIES: u32 = 3;
/// psboot's unit that takes the counter off, and where an image has it.
const BLESS_UNIT: &str = "psboot-bless.service";
const UNIT_DIR: &str = "usr/lib/systemd/system";

/// The deployments that had a good boot as the default entry, the latest last.
const BLESSED: &str = "/var/lib/psboot-ps5/blessed";
/// The deployments that got tries, the latest last.
const TRIED: &str = "/var/lib/psboot-ps5/tried";
/// Where an entries directory whose mount is read-only is bound to be written.
const BIND: &str = "/run/psboot-ps5-entries";

/// The option on this boot's command line, else /etc/kernel/tries as kernel-install reads it; 0 turns counting
/// off.
fn tries() -> u32 {
    tries_of(psboot::kernel_option(opt::BOOT_TRIES), fs::read_to_string("/etc/kernel/tries").ok())
}

fn tries_of(option: Option<String>, file: Option<String>) -> u32 {
    let number = |s: String| s.trim().parse().ok();
    option.and_then(number).or(file.and_then(number)).unwrap_or(TRIES)
}

/// Whether entry options boot `d`: ostree= links, under /sysroot, to its checkout; composefs= is its digest.
fn boots(options: &str, d: &Deployment, sysroot: &Path) -> bool {
    match (Deployment::booted_by(options, sysroot), d) {
        (Some(Deployment::Ostree(link)), Deployment::Ostree(root)) => Some(link) == fs::canonicalize(root).ok(),
        (by, _) => by.as_ref() == Some(d),
    }
}

/// Whether a deployment's boots are counted: one that had no good boot as the default yet (not one rolled back
/// to, or the default again after another was picked in the menu), with the unit that takes the counter off: its own,
/// or one the platform kernel's bundle brings ([`bundle_blesses`]).
fn counts(id: Option<&str>, blessed: &[String], root: &Path, brought: bool) -> bool {
    id.is_some_and(|id| !blessed.iter().any(|b| b == id)) && (brought || root.join(UNIT_DIR).join(BLESS_UNIT).is_file())
}

/// Whether the image in `root` boots on the kernel bundle in `var` and that brings [`BLESS_UNIT`]; the one kept before
/// it too, where there is one, as either may boot.
fn bundle_blesses(root: &Path, var: &Path) -> bool {
    let read = |dir: &str, name: &str| fs::read_to_string(var.join(dir).join(name)).map(|t| words(&t));
    let brings = |dir: &str| read(dir, UNITS).is_ok_and(|u| u.iter().any(|u| u == BLESS_UNIT));
    brings(DIR)
        && (!var.join(PREVIOUS).is_dir() || brings(PREVIOUS))
        && read(DIR, NATIVE).is_ok_and(|n| native(&configs(root, None), &n) == Some(false))
}

/// The entry of `next` gets its tries, unless it has a counter (it is being counted, or failed) or counting
/// is off.
pub fn add_tries(next: &Next) {
    let id = next.deployment.id();
    if !counts(id.as_deref(), &lines(BLESSED), &next.root, bundle_blesses(&next.root, Path::new("/var"))) {
        return;
    }
    let bind = Path::new(BIND);
    match add_tries_in(Path::new("/"), &next.deployment, Path::new("/sysroot"), tries(), bind) {
        Ok(Some(to)) => {
            log!("{}: counting its boots", to.display());
            let there = |id: &str| Deployment::named(id).is_some_and(|d| d.there());
            let tried = with(lines(TRIED), &id.unwrap_or_default(), there);
            if let Err(e) = replace(Path::new(TRIED), tried.as_bytes()) {
                log!("{TRIED}: {e}");
            }
        }
        Ok(None) => {}
        Err(e) => log!("the next deployment's boots are not counted: {e}"),
    }
}

/// ostree keeps an entry's file, counter and all, when another deployment takes its place with the same
/// kernel, arguments and version: the counter is the earlier one's, and a failed one's would keep the new
/// deployment from booting. It goes for a deployment that got no tries; before the next deployment is looked
/// for, which is the default entry's. The first time, the counters there are taken as their deployments' own.
pub fn forget_inherited() {
    let (top, sysroot) = (Path::new("/"), Path::new("/sysroot"));
    if !Path::new(TRIED).is_file() {
        let ids: Vec<String> = counting(top, sysroot).into_iter().map(|c| c.1 + "\n").collect();
        if let Err(e) = replace(Path::new(TRIED), ids.concat().as_bytes()) {
            log!("{TRIED}: {e}");
        }
        return;
    }
    for to in forget_in(top, sysroot, &lines(TRIED), Path::new(BIND)) {
        log!("{}: its counter was another deployment's", to.display());
    }
}

/// After psboot-bless.service took the counter off (or found none to take): this deployment joins the
/// blessed list when it is the default entry's (not one picked in the menu while another is). Whether it is.
pub fn bless() -> Result<bool, String> {
    let Some((Some(me), true)) = next::default_entry().map(|(d, running)| (d.id(), running)) else {
        return Ok(false);
    };
    let list = lines(BLESSED);
    if list.last() == Some(&me) {
        return Ok(true);
    }
    let there = |id: &str| Deployment::named(id).is_some_and(|d| d.there());
    replace(Path::new(BLESSED), with(list, &me, there).as_bytes()).map(|()| true).map_err(|e| format!("{BLESSED}: {e}"))
}

/// On the root `top`: bootc's type 1 entries are in ostree's /boot, or on composefs' ESP mounted there.
fn add_tries_in(
    top: &Path,
    d: &Deployment,
    sysroot: &Path,
    tries: u32,
    bind: &Path,
) -> std::io::Result<Option<PathBuf>> {
    let entries = Mounted(top).entries();
    let Some((file, e)) = entries.iter().find(|(f, e)| type1(f, e) && boots(&e.options.join(" "), d, sysroot)) else {
        return Ok(None);
    };
    let (Some(stem), None, true) = (file.file_stem(), e.tries, tries > 0) else { return Ok(None) };
    let to = file.with_file_name(format!("{}+{tries}.conf", stem.to_string_lossy()));
    rename(file, &to, bind).map(|()| Some(to))
}

/// Whether `file` is entry `e`'s alone: no UKI, nor the configuration of another boot loader.
fn type1(file: &Path, e: &Entry) -> bool {
    e.id.is_none() && file.extension().is_some_and(|x| x == "conf")
}

/// The type 1 entries with a counter: the name without one, the deployment it boots, and the file.
fn counting(top: &Path, sysroot: &Path) -> Vec<(PathBuf, String, PathBuf)> {
    let id = |options: &str| Deployment::booted_by(options, sysroot)?.id();
    let entries = Mounted(top).entries().into_iter().filter(|(f, e)| type1(f, e));
    entries.filter_map(|(f, e)| Some((good(&f)?, id(&e.options.join(" "))?, f))).collect()
}

fn forget_in(top: &Path, sysroot: &Path, tried: &[String], bind: &Path) -> Vec<PathBuf> {
    let stale = counting(top, sysroot).into_iter().filter(|(_, id, _)| !tried.contains(id));
    stale.filter_map(|(to, _, file)| rename(&file, &to, bind).inspect_err(|e| log!("{e}")).ok().map(|()| to)).collect()
}

/// Renames an entry's file; in a directory whose mount is read-only, through a writable bind of it at `bind`.
fn rename(from: &Path, to: &Path, bind: &Path) -> std::io::Result<()> {
    let renamed = match fs::rename(from, to) {
        Err(e) if e.raw_os_error() == Some(libc::EROFS) => rename_bound(from, to, bind)
            .map_err(|b| std::io::Error::new(e.kind(), format!("{e}; through {}: {b}", bind.display()))),
        r => r,
    };
    renamed.map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", from.display())))?;
    let _ = File::open(to.parent().unwrap()).and_then(|d| d.sync_all());
    Ok(())
}

/// The rename in a directory whose mount is read-only while its file system is not, as ostree keeps /sysroot
/// and, from 2026.1, the /boot it binds from there: through a writable bind of the directory at `at`.
fn rename_bound(from: &Path, to: &Path, at: &Path) -> std::io::Result<()> {
    let (Some(dir), Some(from), Some(to)) = (from.parent(), from.file_name(), to.file_name()) else {
        return Err(std::io::ErrorKind::InvalidInput.into());
    };
    fs::create_dir_all(at)?;
    let mount = |args: &[&str]| Command::new("mount").args(args).arg(at).status().is_ok_and(|s| s.success());
    if !mount(&["--bind", &dir.to_string_lossy()]) {
        return Err(std::io::Error::other("not bound"));
    }
    let r = match mount(&["-o", "remount,bind,rw"]) {
        true => fs::rename(at.join(from), at.join(to)),
        false => Err(std::io::Error::other("not writable")),
    };
    let _ = Command::new("umount").arg(at).status();
    r
}

/// A list's lines; none when the file is not there.
fn lines(file: &str) -> Vec<String> {
    fs::read_to_string(file).unwrap_or_default().lines().map(String::from).collect()
}

/// A list of deployments (blessed, tried) with `me` the latest: without those that are gone.
fn with(list: Vec<String>, me: &str, there: impl Fn(&str) -> bool) -> String {
    let mut list: Vec<String> = list.into_iter().filter(|id| id != me && there(id)).collect();
    list.push(me.into());
    list.join("\n") + "\n"
}

/// psboot's replace, in a directory made first when it is not there.
fn replace(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    psboot::config::replace(path, data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tmp(name: &str) -> PathBuf {
        let t = std::env::temp_dir().join(format!("psboot-ps5-count-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(&t).unwrap();
        t
    }

    fn bind(t: &Path) -> PathBuf {
        t.join("bind")
    }

    #[test]
    fn tries_for_the_next_one() {
        let t = tmp("tries");
        let (entries, deploy) = (t.join("boot/loader/entries"), t.join("ostree/deploy/default/deploy/ab.0"));
        let entry = |name: &str, text: &str| fs::write(entries.join(name), format!("linux /vmlinuz\n{text}")).unwrap();
        let b = bind(&t);
        fs::create_dir_all(&entries).unwrap();
        fs::create_dir_all(&deploy).unwrap();
        fs::create_dir_all(t.join("ostree/boot.1/default/cd")).unwrap();
        std::os::unix::fs::symlink("../../../deploy/default/deploy/ab.0", t.join("ostree/boot.1/default/cd/0"))
            .unwrap();
        entry("ostree-1.conf", "options root=x ostree=/ostree/boot.1/default/cd/1\n");
        entry("ostree-2.conf", "options root=x ostree=/ostree/boot.1/default/cd/0\n");
        let d = Deployment::Ostree(deploy.clone());
        assert_eq!(add_tries_in(&t, &d, &t, 0, &b).unwrap(), None);
        assert_eq!(add_tries_in(&t, &d, &t, 3, &b).unwrap(), Some(entries.join("ostree-2+3.conf")));
        assert!(entries.join("ostree-1.conf").is_file());
        assert_eq!(add_tries_in(&t, &d, &t, 3, &b).unwrap(), None, "counted already");
        let c = Deployment::Composefs("c0ffee".into());
        entry("bootc_x-1.conf", "options composefs=?c0ffee rw\n");
        assert_eq!(add_tries_in(&t, &c, &t, 2, &b).unwrap(), Some(entries.join("bootc_x-1+2.conf")));
        entry("bootc_x-2.conf", "options rw composefs.digest=v1-sha512-12:beef\n");
        let v1 = Deployment::Composefs("beef".into());
        assert_eq!(add_tries_in(&t, &v1, &t, 3, &b).unwrap(), Some(entries.join("bootc_x-2+3.conf")));
        // A /boot that cannot be written (read-only): the file named, nothing renamed.
        entry("bootc_x-3.conf", "options rw composefs=f00d\n");
        let mode = |m| fs::set_permissions(&entries, fs::Permissions::from_mode(m)).unwrap();
        mode(0o555);
        let f00d = Deployment::Composefs("f00d".into());
        if fs::write(entries.join("probe"), "").is_err() {
            let e = add_tries_in(&t, &f00d, &t, 3, &b).unwrap_err().to_string();
            assert!(e.contains("bootc_x-3.conf") && entries.join("bootc_x-3.conf").is_file(), "{e}");
        }
        mode(0o755);
        fs::remove_dir_all(&t).unwrap();
    }

    /// ostree swapped another deployment in under an entry it left as it was.
    #[test]
    fn a_counter_of_the_deployment_before() {
        let t = tmp("inherited");
        let (entries, deploy) = (t.join("boot/loader/entries"), t.join("ostree/deploy/default/deploy"));
        fs::create_dir_all(&entries).unwrap();
        fs::create_dir_all(deploy.join("ab.0")).unwrap();
        fs::create_dir_all(deploy.join("cd.0")).unwrap();
        fs::create_dir_all(t.join("ostree/boot.1/default/ef")).unwrap();
        for (n, d) in [("0", "ab.0"), ("1", "cd.0")] {
            let to = format!("../../../deploy/default/deploy/{d}");
            std::os::unix::fs::symlink(to, t.join("ostree/boot.1/default/ef").join(n)).unwrap();
            let text = format!("linux /vmlinuz\noptions root=x ostree=/ostree/boot.1/default/ef/{n}\n");
            fs::write(entries.join(format!("ostree-{n}+0-3.conf")), text).unwrap();
        }
        let mut ids: Vec<String> = counting(&t, &t).into_iter().map(|c| c.1).collect();
        ids.sort();
        assert_eq!(ids, ["default/ab.0", "default/cd.0"]);
        let tried = ["default/cd.0".to_string()];
        assert_eq!(forget_in(&t, &t, &tried, &bind(&t)), [entries.join("ostree-0.conf")]);
        assert!(entries.join("ostree-1+0-3.conf").is_file(), "its own counter stays");
        assert_eq!(forget_in(&t, &t, &tried, &bind(&t)), [] as [PathBuf; 0]);
        fs::remove_dir_all(&t).unwrap();
    }

    fn mount(args: &[&str]) -> bool {
        Command::new("mount").args(args).status().is_ok_and(|s| s.success())
    }

    /// ostree's /boot from 2026.1: a read-only mount of a file system that is not. Needs root.
    #[test]
    fn tries_on_a_read_only_mount() {
        let t = tmp("ro");
        let entries = t.join("boot/loader/entries");
        fs::create_dir_all(&entries).unwrap();
        fs::write(entries.join("bootc_x-1.conf"), "linux /vmlinuz\noptions rw composefs=f00d\n").unwrap();
        let dir = entries.to_str().unwrap();
        if !(mount(&["--bind", dir, dir]) && mount(&["-o", "remount,bind,ro", dir])) {
            let _ = Command::new("umount").arg(dir).status();
            return;
        }
        let r = add_tries_in(&t, &Deployment::Composefs("f00d".into()), &t, 3, &bind(&t));
        let still = fs::write(entries.join("probe"), "").is_err();
        let _ = Command::new("umount").arg(dir).status();
        assert_eq!(r.unwrap(), Some(entries.join("bootc_x-1+3.conf")));
        assert!(still && entries.join("bootc_x-1+3.conf").is_file() && !entries.join("bootc_x-1.conf").exists());
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn counted_deployments() {
        let t = tmp("counts");
        let blessed = ["default/ab.0".to_string()];
        assert!(!counts(Some("default/cd.0"), &blessed, &t, false), "an image without the unit");
        assert!(counts(Some("default/cd.0"), &blessed, &t, true), "the platform brings it");
        assert!(!counts(Some("default/ab.0"), &blessed, &t, true), "a rollback");

        fs::create_dir_all(t.join(UNIT_DIR)).unwrap();
        fs::write(t.join(UNIT_DIR).join(BLESS_UNIT), "").unwrap();
        assert!(counts(Some("default/cd.0"), &blessed, &t, false));
        assert!(!counts(Some("default/ab.0"), &blessed, &t, false), "a rollback");
        assert!(!counts(None, &blessed, &t, false));
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn a_bundle_that_blesses() {
        let t = std::env::temp_dir().join(format!("psboot-ps5-brings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let var = t.join("var");
        let write = |p: PathBuf, text: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        let config = t.join("usr/lib/modules/7.3/config");
        write(config.clone(), "CONFIG_X86=y\n");
        assert!(!bundle_blesses(&t, &var), "no bundle");
        write(var.join(DIR).join(NATIVE), "CONFIG_X86_PS5\n");
        write(var.join(DIR).join(UNITS), "psboot-kernel.service\n");
        assert!(!bundle_blesses(&t, &var), "one without the unit");
        write(var.join(DIR).join(UNITS), "psboot-kernel.service\npsboot-bless.service\n");
        assert!(bundle_blesses(&t, &var));
        write(config, "CONFIG_X86_PS5=y\n");
        assert!(!bundle_blesses(&t, &var), "booted on its own kernel");
        write(t.join("usr/lib/modules/7.3/config"), "CONFIG_X86=y\n");
        write(var.join(PREVIOUS).join(NATIVE), "CONFIG_X86_PS5\n");
        assert!(!bundle_blesses(&t, &var), "the one before may boot, without it");
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn tries_set() {
        let s = |v: &str| Some(v.to_string());
        assert_eq!(tries_of(None, None), TRIES);
        assert_eq!(tries_of(None, s("5\n")), 5);
        assert_eq!(tries_of(s("0"), s("5\n")), 0, "the command line first");
        assert_eq!(tries_of(s("x"), s("")), TRIES);
    }

    #[test]
    fn blessed_list() {
        let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(with(vec![], "b", |_| true), "b\n");
        assert_eq!(with(list(&["a", "b", "c"]), "b", |id| id != "a"), "c\nb\n", "a is gone; b the latest");
    }

    #[test]
    fn lists_in_a_directory_made_first() {
        let t = tmp("lists");
        let file = t.join("var/lib/x/tried");
        replace(&file, b"default/ab.0\n").unwrap();
        assert_eq!(lines(file.to_str().unwrap()), ["default/ab.0"]);
        assert!(lines(t.join("none").to_str().unwrap()).is_empty());
        fs::remove_dir_all(&t).unwrap();
    }
}
