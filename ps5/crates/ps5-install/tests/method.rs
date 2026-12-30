//! `ps5-install method --target m2` against a stand-in runtime whose method is a shell script: the M.2 SSD as the
//! method's devices, the command it is run again with, and the PS5's steps the method runs. The contract and the
//! environment are psboot-install's tests'. Chroots, so: sudo, `cargo test -- --include-ignored`.

use ps5_install::m2;
use ps5_platform::gpt::Entry;
use psboot_test::standin::*;
use std::fs::File;
use std::path::Path;
use std::sync::Mutex;

const BIN: &str = env!("CARGO_BIN_EXE_ps5-install");

/// One install at a time: they share /run/psboot-install-runtime.
static INSTALLING: Mutex<()> = Mutex::new(());

#[test]
#[ignore = "needs root"]
fn method() {
    let _one = INSTALLING.lock().unwrap_or_else(|e| e.into_inner());
    let w = Work::new("ps5-install-method");
    let script = "#!/bin/sh\n[ \"$1\" = contract ] && { echo $METHOD_CONTRACT; exit 0; }\n\
                  echo \"args: $*\"\necho \"command: $METHOD_COMMAND\"\n\
                  env=$(\"$METHOD_PLATFORM\" env) && echo \"env: [$env]\"\n\
                  \"$METHOD_PLATFORM\" devices /dev/null && echo 'devices: done'\n\
                  \"$METHOD_PLATFORM\" devices \"$3\" \"$5\" && echo 'esp: done'\n\
                  \"$METHOD_PLATFORM\" frobnicate || echo 'frobnicate: refused'\nexit 3\n";
    // ps5-install's libraries for the platform's copy.
    let reg = Registry::start(psboot_test::standin::runtime(&w, "rt", script, &[], &[BIN], None), None);

    let ssd = ssd(&w, &m2::parts(SECTORS, true).unwrap());
    let (root, esp) = (ssd.part(1), ssd.part(2));
    let runtime = format!("ghcr.io/test/runtime@{}", reg.with(|s| sha256(&s.manifest())));
    let env = [
        ("PSBOOT_REGISTRY", reg.url.as_str()),
        ("PSBOOT_INSTALL_RUNTIME", runtime.as_str()),
        ("PSBOOT_INSTALL_DISK", ssd.0.as_str()),
    ];

    let (ok, out) = output(BIN, &w, &env, &["method", "convert", "--target", "m2", "-y"]);
    assert!(!ok && out.contains("failed (exit status: 3)"), "the method's exit status is ps5-install's failure");
    let want = format!("args: convert --root {root} --esp {esp} --label ps5root-m2 --format-esp -y");
    assert!(out.lines().any(|l| l == want), "{want}");
    assert!(out.contains("\ncommand: sudo ps5-install method convert --target m2\n"));
    assert!(out.contains("\nenv: []\n"), "{out}");
    assert!(out.contains("\ndevices: done\n") && out.contains("\nfrobnicate: refused\n"));
    assert!(out.contains(&format!("{esp} is the only ESP of {}\nesp: done\n", ssd.0)), "{out}");
    assert!(out.contains("platform: unknown step: frobnicate"));
    assert!(!Path::new("/run/psboot-install-runtime").exists());
}

const SECTORS: u64 = (8 << 30) / 512;

fn write_table(dev: &str, table: &[Entry]) {
    let f = File::options().read(true).write(true).open(dev).unwrap();
    m2::write_table(&f, 0, SECTORS, table, &psboot_install::guid().unwrap()).unwrap();
}

/// The M.2 SSD with `table`, as the kernel shows it.
fn ssd(w: &Work, table: &[Entry]) -> Loop {
    let img = w.p("ssd.img");
    sized(&img, SECTORS * 512);
    write_table(&img.to_string_lossy(), table);
    Loop::partitioned(w, "ssd.img")
}

/// On a table a person changed with `partition`: a smaller root is the method's, another partition is not.
#[test]
#[ignore = "needs root"]
fn method_on_a_divided_ssd() {
    let _one = INSTALLING.lock().unwrap_or_else(|e| e.into_inner());
    let w = Work::new("ps5-install-method-divided");
    let script = "#!/bin/sh\n[ \"$1\" = contract ] && { echo 5; exit 0; }\necho \"args: $*\"\nexit 3\n";
    let reg = Registry::start(psboot_test::standin::runtime(&w, "rt", script, &[], &[BIN], None), None);
    let mut table = m2::parts(SECTORS, true).unwrap();
    let end = table[0].last_lba;
    table[0].last_lba -= 2 << 20;
    let ssd = ssd(&w, &table);
    let runtime = format!("ghcr.io/test/runtime@{}", reg.with(|s| sha256(&s.manifest())));
    let env = [
        ("PSBOOT_REGISTRY", reg.url.as_str()),
        ("PSBOOT_INSTALL_RUNTIME", runtime.as_str()),
        ("PSBOOT_INSTALL_DISK", ssd.0.as_str()),
    ];
    let convert = || output(BIN, &w, &env, &["method", "convert", "--target", "m2", "-y"]).1;

    let out = convert();
    let want = format!("args: convert --root {} --esp {} --label ps5root-m2 --format-esp -y", ssd.part(1), ssd.part(2));
    assert!(out.lines().any(|l| l == want), "{want}");
    let third = Entry {
        n: 3,
        name: "psboot:other".into(),
        first_lba: table[0].last_lba + 1,
        last_lba: end,
        ..table[0].clone()
    };
    table.push(Entry { uuid: psboot_install::guid().unwrap(), ..third });
    write_table(&ssd.0, &table);
    let out = convert();
    assert!(out.contains("partitions are not as ps5-install init makes them") && !out.contains("args: "), "{out}");
}
