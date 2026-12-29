//! Boot counting of the PS5's deployments: psboot's, with psboot-ps5's state files.
use bundle_format::{DIR, NATIVE, PREVIOUS, UNITS, configs, native, words};
use psboot_bootc_layout::count::{BLESS_UNIT, Counter};
use std::fs;
use std::path::Path;

pub const COUNTER: Counter = Counter {
    blessed: "/var/lib/psboot-ps5/blessed",
    tried: "/var/lib/psboot-ps5/tried",
    bind: "/run/psboot-ps5-entries",
    option: crate::opt::BOOT_TRIES,
    brings: |root| bundle_blesses(root, Path::new("/var")),
};

/// Whether the image in `root` boots on the kernel bundle in `var` and that brings [`BLESS_UNIT`]; the one kept before
/// it too, where there is one, as either may boot.
fn bundle_blesses(root: &Path, var: &Path) -> bool {
    let read = |dir: &str, name: &str| fs::read_to_string(var.join(dir).join(name)).map(|t| words(&t));
    let brings = |dir: &str| read(dir, UNITS).is_ok_and(|u| u.iter().any(|u| u == BLESS_UNIT));
    brings(DIR)
        && (!var.join(PREVIOUS).is_dir() || brings(PREVIOUS))
        && read(DIR, NATIVE).is_ok_and(|n| native(&configs(root, None), &n) == Some(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use psboot::bls::Mounted;
    use psboot_bootc_layout::count::add_tries_in;
    use psboot_bootc_layout::next::Deployment;
    use std::path::PathBuf;

    /// The disk tests/bootc-test.sh installed with the ostree backend, mounted at $PSBOOT_PS5_INSTALLED as ostree
    /// mounts /sysroot (read-only).
    fn installed() -> Option<PathBuf> {
        std::env::var_os("PSBOOT_PS5_INSTALLED").map(PathBuf::from)
    }

    fn one<T>(mut all: Vec<T>) -> T {
        assert_eq!(all.len(), 1);
        all.remove(0)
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
    fn installed_load() {
        let Some(top) = installed() else { return };
        let stateroot = one(fs::read_dir(top.join("ostree/deploy")).unwrap().flatten().collect()).path();
        let deploys = fs::read_dir(stateroot.join("deploy")).unwrap().flatten().map(|d| d.path());
        let d = Deployment::Ostree(one(deploys.filter(|p| p.is_dir()).collect()));
        let bind = Path::new(COUNTER.bind);
        let to = add_tries_in(&top, &d, &top, 3, bind).unwrap().expect("the deployment's entry");
        assert!(to.to_string_lossy().ends_with("+3.conf"), "{}", to.display());
        assert!(fs::write(to.with_file_name("probe"), "").is_err(), "still read-only");
        assert_eq!(one(Mounted(&top).entries()).1.tries, Some((3, 0)));
        assert_eq!(add_tries_in(&top, &d, &top, 3, bind).unwrap(), None, "counted already");
    }
}
