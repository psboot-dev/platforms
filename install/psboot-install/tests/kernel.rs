//! `psboot-install kernel ROOT`: a kernel bundle into an ostree root's /var from a stand-in registry, nothing when it
//! is current, the whole of a newer one in its place.

use psboot_test::standin::*;
use std::fs;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_psboot-install");
const REPO: &str = "test/platform-kernel";

fn bundle(release: &str) -> Oci {
    tagged("latest", release)
}

fn tagged(tag: &str, release: &str) -> Oci {
    let files = [
        ("vmlinuz", format!("kernel {release}").into_bytes()),
        ("bundle.img", random(MIB)),
        ("native", b"CONFIG_X86_TEST\n".to_vec()),
        ("cmdline", b"idle=halt\n".to_vec()),
        ("release", format!("{release}\n").into_bytes()),
    ];
    Oci::files(REPO, tag, &files)
}

/// /var's `image` is a variant of the platform's, whose signer the config names for the default: not taken unsigned.
/// Without a config, the signer kept beside `image` counts.
#[test]
fn an_unsigned_variant() {
    let w = Work::new("psboot-install-kernel-variant");
    let dir = w.p("root/var/lib/psboot/kernel");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("image"), format!("ghcr.io/{REPO}:latest\n")).unwrap();
    let reg = Registry::start(vec![], None);
    reg.with(|s| s.oci = vec![bundle("7.3.3")]);
    let conf = w.p("install.conf");
    let run = |text: &str| {
        fs::write(&conf, text).unwrap();
        let args = ["kernel", "root", "--config", conf.to_str().unwrap()];
        output(BIN, &w, &[("PSBOOT_REGISTRY", reg.url.as_str())], &args)
    };
    let unsigned = |(ok, out): (bool, String)| {
        assert!(!ok && out.contains("latest is not signed: it has no SHA256SUMS"), "{out}");
        assert!(!dir.join("vmlinuz").exists());
    };
    const SIGNER: &str = "https://github.com/test/test/.github/workflows/x.yml@refs/heads/main";
    let platform = format!("kernel=ghcr.io/test/platform:latest\nsigner={SIGNER}\n");
    unsigned(run(&format!("{platform}variants=CONFIG_X ghcr.io/{REPO}:latest\n")));
    fs::write(dir.join("signer"), format!("ghcr.io/{REPO}:latest {SIGNER}\n")).unwrap();
    unsigned(run(""));
    // Another reference's says nothing of this one.
    fs::write(dir.join("signer"), format!("ghcr.io/test/platform:latest {SIGNER}\n")).unwrap();
    let (ok, out) = run(&platform);
    assert!(ok && out.contains("its signature not checked"), "{out}");
}

/// The distribution's variant, and after its upgrade the new version's.
#[test]
fn a_distributions_variant() {
    let w = Work::new("psboot-install-kernel-distribution");
    fs::create_dir_all(w.p("root/etc")).unwrap();
    fs::create_dir_all(w.p("root/var")).unwrap();
    let image = |v: &str| format!("ghcr.io/{REPO}:latest-debian-{v}");
    let variants = format!("debian:13 {} debian:14 {}", image("13"), image("14"));
    fs::write(w.p("install.conf"), format!("kernel=ghcr.io/{REPO}:latest\nvariants={variants}\n")).unwrap();
    let reg = Registry::start(vec![], None);
    reg.with(|s| {
        s.oci = vec![bundle("7.3.3"), tagged("latest-debian-13", "13-ps5"), tagged("latest-debian-14", "14-ps5")]
    });
    for v in ["13", "14"] {
        fs::write(w.p("root/etc/os-release"), format!("ID=debian\nVERSION_ID=\"{v}\"\n")).unwrap();
        for current in [false, true] {
            let args = ["kernel", "root", "--config", "install.conf"];
            let (ok, out) = output(BIN, &w, &[("PSBOOT_REGISTRY", reg.url.as_str())], &args);
            assert!(ok && out.contains("is current") == current, "{out}");
        }
        let has = |f: &str| fs::read_to_string(w.p("root/var/lib/psboot/kernel").join(f)).unwrap();
        assert_eq!((has("release"), has("image")), (format!("{v}-ps5\n"), format!("{}\n", image(v))));
    }
}

/// The same without a config, as in an OS: the running bundle has the variants, and its signer signs them.
#[test]
fn the_running_bundles_variants() {
    let w = Work::new("psboot-install-kernel-brought");
    for d in ["root/etc", "root/var", "run"] {
        fs::create_dir_all(w.p(d)).unwrap();
    }
    let image = |v: &str| format!("ghcr.io/{REPO}:latest-debian-{v}");
    fs::write(w.p("run/variants"), format!("debian:13 {}\ndebian:14 {}\n", image("13"), image("14"))).unwrap();
    let reg = Registry::start(vec![], None);
    reg.with(|s| s.oci = vec![tagged("latest-debian-13", "13-ps5"), tagged("latest-debian-14", "14-ps5")]);
    let run = |v: &str| {
        fs::write(w.p("root/etc/os-release"), format!("ID=debian\nVERSION_ID={v}\n")).unwrap();
        let run = w.p("run");
        let env = [("PSBOOT_REGISTRY", reg.url.as_str()), ("PSBOOT_INSTALL_RUN", run.to_str().unwrap())];
        output(BIN, &w, &env, &["kernel", "root", "--config", "none.conf"])
    };
    fs::write(w.p("none.conf"), "").unwrap();
    for v in ["13", "14"] {
        let (ok, out) = run(v);
        assert!(ok, "{out}");
        assert_eq!(fs::read_to_string(w.p("root/var/lib/psboot/kernel/image")).unwrap(), format!("{}\n", image(v)));
    }
    fs::write(w.p("run/signer"), format!("ghcr.io/{REPO}:latest a-workflow\n")).unwrap();
    let (ok, out) = run("13");
    assert!(!ok && out.contains("debian-13 is not signed"), "{out}");
}

/// A config that cannot be read names no signer: nothing is fetched by it.
#[test]
fn a_config_that_is_not_there() {
    let w = Work::new("psboot-install-kernel-no-config");
    let env = [("PSBOOT_KERNEL_BUNDLE", "ghcr.io/test/platform-kernel:latest")];
    for command in ["kernel", "setup"] {
        let (ok, out) = output(BIN, &w, &env, &[command, "root", "--config", "/nonexistent"]);
        assert!(!ok && out.contains("/nonexistent: "), "{out}");
    }
}

#[test]
fn a_channel_for_another_command() {
    let w = Work::new("psboot-install-channel");
    let (ok, out) = output(BIN, &w, &[], &["store", "image", "--to", "dir", "--channel", "beta"]);
    assert!(!ok && out.contains("--channel is for kernel"), "{out}");
}

#[test]
fn kernel() {
    let w = Work::new("psboot-install-kernel");
    let root = w.p("root");
    let var = root.join("ostree/deploy/default/var");
    fs::create_dir_all(&var).unwrap();
    let conf = w.p("none.conf");
    fs::write(&conf, "").unwrap();
    let reg = Registry::start(vec![], None);
    reg.with(|s| s.oci = vec![bundle("7.3.3")]);
    let run = || {
        let o = Command::new(BIN)
            .args(["kernel", root.to_str().unwrap(), "--config", conf.to_str().unwrap()])
            .envs([
                ("PSBOOT_REGISTRY", reg.url.as_str()),
                ("PSBOOT_KERNEL_BUNDLE", "ghcr.io/test/platform-kernel:latest"),
            ])
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
        eprint!("{out}");
        assert!(o.status.success());
        out
    };
    let dir = var.join("lib/psboot/kernel");

    assert!(run().contains("the kernel 7.3.3 from"));
    assert_eq!(fs::read_to_string(dir.join("vmlinuz")).unwrap(), "kernel 7.3.3");
    assert_eq!(fs::read_to_string(dir.join("cmdline")).unwrap(), "idle=halt\n");

    reg.with(|s| s.blobs_asked.clear());
    // From another tag, with the same files.
    fs::write(dir.join("image"), "ghcr.io/test/platform-kernel:0123456789ab\n").unwrap();
    assert!(run().contains("is current"));
    assert!(reg.with(|s| s.blobs_asked.is_empty()), "nothing downloaded");
    assert_eq!(fs::read_to_string(dir.join("image")).unwrap(), "ghcr.io/test/platform-kernel:latest\n");

    reg.with(|s| s.oci = vec![bundle("7.3.4")]);
    assert!(run().contains("the kernel 7.3.4 from"));
    assert_eq!(fs::read_to_string(dir.join("vmlinuz")).unwrap(), "kernel 7.3.4");
    assert_eq!(fs::read_to_string(dir.join("release")).unwrap(), "7.3.4\n");
    assert_eq!(fs::read_to_string(dir.join("image")).unwrap(), "ghcr.io/test/platform-kernel:latest\n");
    let left: Vec<_> = fs::read_dir(dir.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 2, "only the bundle and the lock are left: {left:?}");
}

/// `setup` of a mounted root: the bundle, and OpenRC's services where that starts it; not where its initramfs would not
/// take the modules along, unless forced.
#[test]
fn a_root_set_up() {
    let w = Work::new("psboot-install-setup");
    let root = w.p("root");
    for d in ["var", "sbin", "bin", "usr/bin", "etc/init.d"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    for f in ["bin/busybox", "sbin/openrc-run", "usr/bin/booster"] {
        fs::write(root.join(f), "").unwrap();
    }
    std::os::unix::fs::symlink("/bin/busybox", root.join("sbin/init")).unwrap();
    let reg = Registry::start(vec![], None);
    reg.with(|s| s.oci = vec![bundle("7.3.3")]);
    let conf = w.p("install.conf");
    fs::write(&conf, format!("kernel=ghcr.io/{REPO}:latest\n")).unwrap();
    let conf = conf.to_str().unwrap();
    let run = |more: &[&str]| {
        output(
            BIN,
            &w,
            &[("PSBOOT_REGISTRY", reg.url.as_str())],
            &[&["--config", conf, "setup", "root"], more].concat(),
        )
    };
    let at = root.join("var/lib/psboot/kernel/vmlinuz");
    let (ok, out) = run(&[]);
    assert!(!ok && out.contains("booster") && !at.exists(), "{out}");
    let (ok, out) = run(&["--force"]);
    assert!(ok && out.contains("rc-update add psboot-kernel-up"), "{out}");
    assert!(at.is_file() && root.join("etc/init.d/psboot-kernel").is_file());
    let (ok, out) = output(BIN, &w, &[], &["kernel", "root", "--force"]);
    assert!(!ok && out.contains("--force is for setup"), "{out}");
    let (ok, out) = output(BIN, &w, &[], &["kernel", "root", "other", "--channel", "beta"]);
    assert!(!ok && out.contains("unknown command: kernel root other"), "{out}");
}
