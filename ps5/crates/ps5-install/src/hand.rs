//! The M.2 SSD divided by a person (psboot_install::partition), and the system on the partitions they chose
//! (psboot_install::Chosen): its ESP is the one init makes.
use crate::m2::{self, disk_path, esp_files};
use ps5_platform::gpt::{self, Entry, Layout};
use ps5_platform::root::M2_ROOT;
use psboot_blk::free::MARK;
use psboot_blk::root::part_path;
use psboot_install::{Chosen, Divided, Res, Root, Target, load_modules, log, named_drive, partition};
use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::path::Path;

struct M2Drive;

static M2_DRIVE: M2Drive = M2Drive;

impl Divided for M2Drive {
    /// Not one shown whole, where PS5 OS's areas would be free space.
    fn read(&self, f: &File, sector: u64) -> Res<(Layout, Vec<Entry>)> {
        match gpt::plain(f) {
            true => gpt::both(f, sector),
            false => Err(m2::no_table(f, seek_end(f)? / 512).into()),
        }
    }

    /// init's for its label, which stage-1 looks for.
    fn name(&self, label: &str) -> Res<String> {
        Ok(if label == M2_ROOT { label.into() } else { format!("{MARK}{label}") })
    }

    fn esp(&self, disk: &str, was: &[Entry], _named: Option<&str>) -> Option<String> {
        gpt::m2_esp(was).map(|n| part_path(disk, n))
    }

    fn boot_files(&self, disk: &str, tree: &Path, root: &Root) -> Res {
        match self.esp(disk, &self.read(&open(disk)?, 512)?.1, None) {
            Some(esp) => esp_files(&esp, tree, Some(&root.label)),
            None => {
                log(&format!("{disk} has no ESP for psboot"));
                Ok(())
            }
        }
    }
}

fn seek_end(mut f: &File) -> Res<u64> {
    f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())
}

fn open(disk: &str) -> Res<File> {
    File::open(disk).map_err(|e| format!("{disk}: {e}"))
}

/// The M.2 SSD's path when `drive` is it, by its path or its name.
pub fn only_m2(drive: &str) -> Res<String> {
    let disk = disk_path()?;
    match drive == disk || format!("/dev/{drive}") == disk {
        true => Ok(disk),
        false => Err(format!("{drive} is not the M.2 SSD; not changing it")),
    }
}

/// `target=part`: only on the M.2 SSD.
pub fn target(conf: &str) -> Res<Box<dyn Target>> {
    named_drive(conf)?.map(|d| only_m2(&d)).transpose()?;
    Ok(Box::new(Chosen::new(&M2_DRIVE, conf)?))
}

/// `partition DRIVE [--erase] [-- PROGRAM ARGS...]`: psboot-install's; with `erase`, the M.2 SSD first gets a table
/// with only an ESP, unless it has a Linux partition.
pub fn command(drive: &str, erase: bool, yes: bool, program: &[&str]) -> Res {
    let disk = only_m2(drive)?;
    if erase {
        m2::init_empty(yes)?;
    }
    // stage-1 has no modprobe.
    load_modules("partition.list");
    partition(&M2_DRIVE, &disk, program)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::m2::{layout, write_table};

    #[test]
    fn the_table_of_a_divided_ssd() {
        let img = std::env::temp_dir().join(format!("ps5-divided-{}.img", std::process::id()));
        let f = File::options().read(true).write(true).create(true).truncate(true).open(&img).unwrap();
        f.set_len(8 << 30).unwrap();
        assert!(M2_DRIVE.read(&f, 512).is_err());
        let sectors = (8 << 30) / 512;
        let (start, end, _) = layout(sectors);
        let was = m2::parts(sectors, false).unwrap();
        write_table(&f, 0, sectors, &was, &psboot_install::guid().unwrap()).unwrap();
        assert_eq!(M2_DRIVE.esp("/dev/nvme0n1", &was, Some("/dev/sda1")).as_deref(), Some("/dev/nvme0n1p2"));
        let root = Entry {
            n: 1,
            kind: gpt::ROOT_X86_64.into(),
            uuid: psboot_install::guid().unwrap(),
            name: M2_DRIVE.name("bazzite").unwrap(),
            first_lba: start,
            last_lba: end,
            attrs: gpt::NO_AUTO,
        };
        let now = [vec![root], was.clone()].concat();
        M2_DRIVE.write(&f, 512, &was, &now).unwrap();
        assert_eq!(M2_DRIVE.read(&f, 512).unwrap().1, now);
        assert_eq!(now[0].name, "psboot:bazzite");
        // Changed since it was read.
        assert!(M2_DRIVE.write(&f, 512, &was, &now).is_err());
        let _ = std::fs::remove_file(&img);
    }
}
