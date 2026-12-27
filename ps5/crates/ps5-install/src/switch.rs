//! `ps5-install switch [IMAGE]`: an installed ps5-* system onto the image it is made from, which boots on the
//! platform kernel's bundle. The bundle comes first; the switch itself is bootc's, a new deployment for the next
//! start, with the running one kept for a rollback.
use crate::platform::{ENV, NATIVE, distributions_bundle, ogc_bundle};
use psboot_install::{Res, ask, log, me, run};
use psboot_registry::size;
use std::path::Path;
use std::process::Command;

const BUNDLE: &str = "/var/lib/psboot/kernel";

/// The label psboot's images name the image they are made from with.
const BASE: &str = "dev.psboot.images.base";

/// The label a Fedora-made image names its kernel with: 7.3.9-ogc1.1.fc45.x86_64.
const KERNEL: &str = "ostree.linux";

/// `image`'s label `name` in the registry.
fn label(image: &str, name: &str) -> Res<String> {
    let (format, from) = (format!("{{{{index .Labels \"{name}\"}}}}"), format!("docker://{image}"));
    let o = Command::new("skopeo").args(["inspect", "--format", &format, &from]).output();
    let o = o.map_err(|e| format!("skopeo: {e}"))?;
    if !o.status.success() {
        return Err(format!("{image}: {}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim().into())
}

/// The platform kernel's bundle for an image with the kernel `linux`, unless `named` names one: its distribution's, else
/// the one on OGC's for an OGC kernel; None: the one the system has, or the default.
fn bundle(linux: &str, named: Option<String>) -> Option<String> {
    let ogc = linux.contains("-ogc");
    let version = |tag| linux.split('.').find_map(|w| w.strip_prefix(tag)?.parse::<u32>().ok());
    let distribution = version("fc").map(|v| format!("fedora:{v}")).or(version("el").map(|v| format!("rhel:{v}")));
    let its = || distribution.and_then(|d| distributions_bundle(&d, ogc));
    named.filter(|n| !n.trim().is_empty()).or_else(its).or_else(|| ogc.then(ogc_bundle))
}

/// `image` as bootc takes it: a registry's reference.
fn to(image: Option<&str>, base: impl FnOnce() -> Res<String>) -> Res<String> {
    match image {
        Some(i) if i.starts_with('-') || !i.contains('/') => Err(format!("{i}: not an image")),
        Some(i) => Ok(i.into()),
        None => match base() {
            Ok(b) if b.contains('/') => Ok(b),
            Ok(_) => Err("not known what the system's image is made from; name the image to switch to".into()),
            Err(e) => Err(format!("{e}; name the image to switch to")),
        },
    }
}

pub fn command(image: Option<&str>, yes: bool, followed: impl FnOnce() -> Res<String>) -> Res {
    let image = to(image, || label(&followed()?, BASE))?;
    let bundle = bundle(&label(&image, KERNEL)?, std::env::var(ENV).ok());
    let mib = size(&image)? >> 20;
    log(&format!("{image}: {mib} MiB at most to download"));
    let from = bundle.as_ref().map(|b| format!(" from {b}")).unwrap_or_default();
    log(&format!("1. the platform kernel's bundle{from} into {BUNDLE}: an image without {NATIVE} boots on it"));
    log("2. its psboot onto the boot partition, when newer");
    log("3. bootc switch: the image for the next start; /etc, /var and the users stay");
    ask(yes, "The running system stays as the rollback (sudo bootc rollback, or psboot's menu).", "switch")?;
    match Command::new(me()).arg("kernel").envs(bundle.iter().map(|b| (ENV, b))).status() {
        Ok(s) if s.success() => {}
        Ok(s) => return Err(format!("the platform kernel's bundle: {s}; the system boots as before")),
        Err(e) => return Err(format!("ps5-install kernel: {e}")),
    }
    // An older bundle's: the image's own psboot, which is on the boot partition already.
    let efi = format!("{BUNDLE}/psboot.efi");
    if Path::new(&efi).is_file() {
        run("psbootctl", &["--graceful", "update", &efi], 0)?;
    }
    // Its progress is the person's to see.
    match Command::new("bootc").args(["switch", &image]).status() {
        Ok(s) if s.success() => {}
        Ok(s) => return Err(format!("bootc switch {image}: {s}; the system boots as before")),
        Err(e) => return Err(format!("bootc: {e}")),
    }
    log(&format!("{image} starts at the next restart: sudo systemctl reboot"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_bundle() {
        let f45 = distributions_bundle("fedora:45", true);
        assert!(f45.as_ref().is_some_and(|b| b.ends_with(":latest-fedora-45-ogc")));
        assert_eq!(bundle("7.3.9-ogc1.1.fc45.x86_64", None), f45);
        assert_eq!(bundle("7.3.9-ogc1.1.fc45.x86_64", Some(String::new())), f45);
        assert_eq!(bundle("7.3.9-ogc1.1.fc46.x86_64", None), Some(ogc_bundle()));
        let named = Some("ghcr.io/x/y:pr-1".to_string());
        assert_eq!(bundle("7.3.9-ogc1.1.fc45.x86_64", named.clone()), named);
        for (linux, distribution) in [("7.3.8-200.fc45.x86_64", "fedora:45"), ("6.12.0-55.9.1.el10.x86_64", "rhel:10")]
        {
            assert_eq!(bundle(linux, None), distributions_bundle(distribution, false), "{linux}");
        }
        for linux in ["7.3.8-200.fc46.x86_64", "", "<no value>"] {
            assert_eq!(bundle(linux, None), None);
        }
    }

    #[test]
    fn where_to() {
        let none = || Err("not asked".into());
        assert_eq!(to(Some("ghcr.io/x/y:z"), none).as_deref(), Ok("ghcr.io/x/y:z"));
        assert_eq!(to(Some("--apply"), none), Err("--apply: not an image".into()));
        let base = "ghcr.io/ublue-os/bazzite:stable";
        assert_eq!(to(None, || Ok(base.into())).as_deref(), Ok(base));
        // Without the label, skopeo prints an empty line or, by its version, "<no value>".
        for base in [Ok(""), Ok("<no value>"), Err("skopeo: not found")] {
            let e = to(None, || base.map(String::from).map_err(String::from)).unwrap_err();
            assert!(e.contains("name the image"), "{e}");
        }
    }
}
