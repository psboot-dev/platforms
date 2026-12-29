//! The PS5's part of `ps5-install method ARGS` (psboot_install::method): `--target m2|usb` names a drive, which the
//! method gets as devices; the PS5's steps it asks for while it runs are [`step`]'s.
use crate::m2::{self, disk_path, layout, open_disk, part};
use crate::{keep_cmdline, own_kernel, shipped_boot_files, usb};
use ps5_platform::gpt::{self, Entry};
use ps5_platform::probe::probe;
use ps5_platform::root::{M2_ESP, M2_ROOT, USB_ROOT};
use ps5_platform::{boot_files, write_boot_files};
use psboot_install::Drive;
use psboot_install::image_psboot;
use psboot_install::{Res, log, with_mounted};
use std::fs;
use std::path::Path;

/// What `--target` stands for: the method's arguments; for the USB drive, its FAT, whose psboot goes back after
/// the method.
pub fn drive(target: &str) -> Res<Drive> {
    match target {
        "m2" => m2_drive(),
        "usb" => {
            let (root, fat) = usb::partitioned(0)?;
            let args = ["--root", &root, "--esp", &fat, "--label", USB_ROOT].map(String::from).to_vec();
            let parts = vec![root, fat.clone()];
            // The method formats the FAT, which is the loader's, and bootctl puts systemd-boot on it: psboot goes back,
            // the new install's, else (an image that boots the platform kernel) the one there before, with the default
            // cmdline.txt.
            let mut before: Option<(Vec<u8>, Vec<u8>)> = None;
            let _ = with_mounted(&fat, |m| {
                if let Some((s, u)) = boot_files(m) {
                    before = fs::read(s).and_then(|s| Ok((s, fs::read(u)?))).ok();
                }
                Ok(())
            });
            let done = |m: &Path| keep_cmdline(m).map(|()| own_kernel(m));
            let then = move |tree: &Path| match (image_psboot(tree), &before) {
                (Ok(efi), _) => {
                    log("FAT partition: the new install's psboot");
                    with_mounted(&fat, |m| shipped_boot_files(m, &efi).and_then(|()| done(m)))
                }
                (Err(e), Some((shim, uki))) => {
                    log(&format!("FAT partition: its psboot from before the install ({e})"));
                    with_mounted(&fat, |m| {
                        write_boot_files(m, shim, uki).map_err(|e| format!("{}: {e}", m.display()))?;
                        done(m)
                    })
                }
                (Err(e), None) => Err(e),
            };
            Ok(Drive { args, parts, then: Some(Box::new(then)) })
        }
        _ => Err(format!("target {target}: m2 or usb")),
    }
}

/// The M.2 SSD's root and ESP as `ps5-install init` makes them, which the method may format. A new install's psboot goes
/// onto the ESP, with the root's label in its cmdline.txt.
fn m2_drive() -> Res<Drive> {
    let disk = disk_path()?;
    let d = open_disk()?;
    // Checked before anything is changed.
    let (_, table) = gpt::both(&d.f, 512).map_err(|e| format!("{disk}: {e}"))?;
    let sectors = d.size / 512;
    drop(d);
    let root =
        table.iter().find(|e| e.n == 1 && e.name == M2_ROOT).ok_or_else(|| format!("{disk} has no {M2_ROOT}"))?;
    m2::esp()?;
    if !as_init_makes(&table, root, sectors) {
        return Err(format!("{disk}'s partitions are not as ps5-install init makes them"));
    }
    let args = ["--root", &part(1)?, "--esp", &part(2)?, "--label", M2_ROOT, "--format-esp"].map(String::from).to_vec();
    let then = |tree: &Path| {
        let (esp, root) = (part(2)?, part(1)?);
        let label = probe(Path::new(&root)).map(|f| f.label).filter(|l| !l.is_empty());
        m2::esp_files(&esp, tree, label.as_deref())
    };
    Ok(Drive { args, parts: vec![disk], then: Some(Box::new(then)) })
}

/// Whether `table` is `root`, partition 1, and the ESP, where init puts them. A person may have made the root smaller.
fn as_init_makes(table: &[Entry], root: &Entry, sectors: u64) -> bool {
    let esp = table.iter().any(|e| e.n == 2 && e.kind == gpt::ESP && e.name == M2_ESP);
    esp && table.len() == 2 && root.first_lba == layout(sectors).0
}

/// The step the method asks for, run as the runtime's METHOD_PLATFORM (psboot_install::METHOD_PLATFORM) inside it.
/// `devices DEV`: nothing to do, as lsblk and bootc read any drive of the PS5's themselves.
pub fn step(step: &[String]) -> Res {
    match step.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["devices", _] => Ok(()),
        _ => Err(format!("unknown step: {}", step.join(" "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        assert_eq!(drive("ssd").err().as_deref(), Some("target ssd: m2 or usb"));
    }

    #[test]
    fn the_partitions_as_the_table_has_them() {
        let sectors = (8 << 30) / 512;
        let (_, end, esp_end) = layout(sectors);
        let table = m2::parts(sectors, true).unwrap();
        let root = |last_lba| Entry { last_lba, ..table[0].clone() };
        let ok = |t: &[Entry]| as_init_makes(t, &t[0], sectors);
        assert!(ok(&table));
        let smaller = [root(end - 2048), table[1].clone()];
        assert!(ok(&smaller));
        let third = Entry { n: 3, first_lba: end - 2047, last_lba: end, ..root(end) };
        assert!(!ok(&[&smaller[..], std::slice::from_ref(&third)].concat()));
        // No ESP, and another partition 2.
        assert!(!ok(&[root(end)]));
        assert!(!ok(&[root(end), Entry { n: 2, first_lba: end + 1, last_lba: esp_end, ..third }]));
    }
}
