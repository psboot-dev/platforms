//! psboot on a BIOS PC: uboot-shim on the disk its psboot.efi is on, started by the MBR ([`crate::boot`]). Two ways
//! to psboot.efi, tried in this order: the MBR's code reads its blocks, on any controller but not from btrfs, and
//! U-Boot its path, from FAT, ext4 and btrfs on the controllers it has drivers for.
use crate::boot::{self, App};
use crate::{BEFORE, OWN, Opts, Result, places, put, read};
use psboot_blk::mounts::{Mount, OnDisk, mount_of, mounts, on_disk};
use psboot_blk::{gpt, root};
use psboot_chain::load::{self, Part};
use psboot_formats::gpt::crc32;
use psboot_rt::efivar;
use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

/// The boot sector before psboot's ([`boot::saved`]), in psboot's directory.
const SECTOR_BEFORE: &str = "psboot/boot-sector.old";
/// The drivers of the controllers U-Boot has one for too.
const DRIVERS: [&str; 8] = ["nvme", "ahci", "virtio_blk", "ata_piix", "ata_generic", "sdhci-pci", "usb-storage", "uas"];

/// Whether an MBR starts this machine: no UEFI, or psboot's U-Boot in its place.
fn by_mbr() -> bool {
    !Path::new("/sys/firmware/efi").exists() || efivar::text("LoaderFirmwareInfo").is_some_and(|f| f.contains("U-Boot"))
}

/// The directory with EFI/psboot/psboot.efi, and what it is on.
pub struct Place {
    pub dir: PathBuf,
    disk: PathBuf,
    sector: u64,
    part: Part,
    partuuid: String,
    fs: String,
    /// `dir` on its file system, btrfs' from the top level: without the last `/`.
    on: String,
}

/// The partition `dir` is on, its file system, and `dir` on that.
fn part_of(dir: &Path) -> Result<(OnDisk, String, String)> {
    let at = |e: std::io::Error| format!("{}: {e}", dir.display());
    let real = fs::canonicalize(dir).map_err(at)?;
    let name = real.to_str().ok_or("a path that is not UTF-8")?;
    let mountinfo = fs::read_to_string("/proc/self/mountinfo").map_err(at)?;
    let Mount { root: top, at: point, kind: fs, dev, .. } =
        mount_of(&mountinfo, name).ok_or_else(|| format!("{name}: not in mountinfo"))?;
    let on = [top.trim_end_matches('/'), name[point.len()..].trim_matches('/')].join("/");
    let sys = fs::canonicalize(&dev).ok().and_then(|d| Some(Path::new("/sys/class/block").join(d.file_name()?)));
    let sys = sys.and_then(|s| fs::canonicalize(s).ok());
    let p =
        sys.as_deref().and_then(on_disk).ok_or_else(|| format!("{name} is on {dev}, not on a partition of a disk"))?;
    Ok((p, fs.into(), on.trim_end_matches('/').into()))
}

/// `dir`'s place, on a partition of a disk.
fn place(dir: &Path) -> Result<Place> {
    let (p, fs, on) = part_of(dir)?;
    let gpt = gpt::table(&p.disk, p.sector).into_iter().find(|e| e.n == p.n).map(|e| e.uuid);
    let partuuid = match gpt {
        Some(uuid) => uuid,
        None => {
            let mut b = [0; 4];
            let r = File::open(&p.disk).and_then(|f| f.read_exact_at(&mut b, 0x1b8));
            r.map_err(|e| format!("{}: {e}", p.disk.display()))?;
            format!("{:08x}-{:02x}", u32::from_le_bytes(b), p.n)
        }
    };
    let part = Part::new(&partuuid, p.n, p.start, p.size).ok_or("a bad partition UUID")?;
    Ok(Place { dir: dir.into(), disk: p.disk, sector: p.sector, part, partuuid, fs, on })
}

/// The place on `dir` that its disk's MBR starts psboot from.
pub fn started(dir: &Path) -> Option<Place> {
    place(dir).ok().filter(Place::is_installed)
}

/// Whether the BIOS finds what is written to the disk with the sysfs directory `sys` at the start of a disk: not on a
/// RAID, but on one of mirrored disks with their metadata at the end.
fn starts_a_disk(sys: &Path) -> bool {
    let md = |f: &str| fs::read_to_string(sys.join("md").join(f)).unwrap_or_default().trim().to_string();
    let at_end = |v: &str| matches!(v, "0.90" | "1.0") || v.starts_with("external");
    let mut of = fs::read_dir(sys.join("slaves")).into_iter().flatten().flatten();
    !sys.join("md").exists()
        || md("level") == "raid1" && at_end(&md("metadata_version")) && !of.any(|d| d.path().join("partition").exists())
}

/// Where `install` puts psboot for the MBR of `disk`; without one, where an MBR starts it already.
pub fn target(o: &Opts, disk: Option<&str>) -> Result<Place> {
    if !by_mbr() {
        return Err("this machine starts by UEFI, which reads no MBR: psbootctl install".into());
    }
    let found: Vec<Result<Place>> = places(o).iter().map(|d| place(d)).collect();
    let Some(disk) = disk else {
        if let Some(p) = found.iter().position(|p| p.as_ref().is_ok_and(Place::is_installed)) {
            return found.into_iter().nth(p).unwrap();
        }
        let d = found.into_iter().find_map(Result::ok).map_or("<disk>".into(), |p| p.disk.display().to_string());
        return Err(format!("no disk's MBR starts psboot yet: psboot-bios install {d}"));
    };
    let dev = fs::canonicalize(disk).map_err(|e| format!("{disk}: {e}"))?;
    let name = dev.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let whole = root::disk_of(&name);
    if whole != name {
        return Err(format!("{disk} is a partition; its disk is /dev/{whole}"));
    }
    if !starts_a_disk(&Path::new("/sys/class/block").join(&name)) {
        return Err(format!("{disk} is a RAID whose start is not its disks' own: a BIOS cannot start it"));
    }
    let mut why = vec![];
    for p in found {
        match p {
            Ok(p) if p.disk == dev => return Ok(p),
            Ok(p) => why.push(format!("{} is on {}", p.dir.display(), p.disk.display())),
            Err(e) => why.push(e),
        }
    }
    Err(format!("{}: the boot code reads only its own disk", why.join(", ")))
}

impl Place {
    fn open(&self, write: bool) -> Result<File> {
        File::options().read(true).write(write).open(&self.disk).map_err(|e| self.at(e))
    }

    fn at(&self, e: std::io::Error) -> String {
        format!("{}: {e}", self.disk.display())
    }

    fn file(&self) -> PathBuf {
        self.dir.join(OWN)
    }

    /// Of the command line in the boot code: this place.
    fn dir_option(&self) -> String {
        format!("psboot.dir=PARTUUID={}:{}/psboot", self.partuuid, self.on)
    }

    /// The boot code on its disk, where that is psboot's.
    fn on_disk(&self) -> Option<Vec<u8>> {
        boot::installed(&self.open(false).ok()?).ok()?
    }

    /// The boot code on its disk, where that is psboot's for this place.
    fn installed(&self) -> Option<Vec<u8>> {
        self.on_disk().filter(|b| boot::line(b).split_whitespace().any(|w| w == self.dir_option()))
    }

    /// That the disk's MBR starts a psboot in another place.
    fn elsewhere(&self) -> Option<String> {
        let dir = named(&self.on_disk()?).filter(|_| !self.is_installed())?;
        Some(format!("{}: its MBR starts another psboot, on {dir}", self.disk.display()))
    }

    fn is_installed(&self) -> bool {
        self.installed().is_some()
    }

    /// Before anything is written: whether `shim` has a place, and the command line one for the directory.
    pub fn check(&self, shim: &[u8]) -> Result {
        if self.on.contains(char::is_whitespace) {
            return Err(format!("{}: a space in its path", self.dir.display()));
        }
        boot::fits(&self.open(false)?, self.sector, shim.len()).map_err(|e| self.at(e))?;
        if !["vfat", "ext4", "xfs"].contains(&&*self.fs) {
            self.by_path()?;
        }
        Ok(())
    }

    /// `shim`; the one in the boot code `have` where that has no room, or is none.
    fn newer_shim(&self, shim: &[u8], have: Vec<u8>) -> Result<Vec<u8>> {
        if shim.is_empty() {
            return Ok(have);
        }
        match boot::fits(&self.open(false)?, self.sector, shim.len()) {
            Ok(()) => Ok(shim.into()),
            Err(e) => {
                println!("{}: the uboot-shim there stays", self.at(e));
                Ok(have)
            }
        }
    }

    /// The blocks of `file`, whose bytes are `data`, for the MBR's code, as the disk has them.
    fn blocks(&self, file: &Path, data: &[u8]) -> Result<App> {
        if self.fs == "btrfs" {
            return Err("btrfs moves its blocks".into());
        }
        let f = File::open(file).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        let (size, blocks) = fibmap(&f, data.len()).map_err(|e| format!("its blocks: {e}"))?;
        let app = App::new(data.len(), blocks, size / boot::SECTOR as u32, self.part.start);
        let app = app.map_err(|e| e.to_string())?;
        match app.read(&self.disk) {
            Ok(b) if b == data => Ok(app),
            Ok(_) => Err("its blocks are not where the file system says".into()),
            Err(e) => Err(self.at(e)),
        }
    }

    /// Whether U-Boot can read psboot.efi.
    fn by_path(&self) -> Result {
        if !["vfat", "ext4", "btrfs"].contains(&&*self.fs) {
            return Err(format!("U-Boot reads no {}", self.fs));
        }
        let sys = Path::new("/sys/class/block").join(self.disk.file_name().unwrap_or_default());
        let sys = fs::canonicalize(&sys).map_err(|e| format!("{}: {e}", sys.display()))?;
        if self.fs == "btrfs" && devices(&self.disk, self.part.n) > 1 {
            return Err("U-Boot reads no btrfs over several devices".into());
        }
        let name = sys.file_name().unwrap_or_default().to_string_lossy();
        let drivers = sys.ancestors().filter_map(|d| fs::read_link(d.join("driver")).ok());
        let drivers: Vec<String> = drivers.filter_map(|d| Some(d.file_name()?.to_str()?.into())).collect();
        // An NVMe drive's namespace may be on no device (native multipath), a loop device's is a test's.
        let known =
            name.starts_with("nvme") || name.starts_with("loop") || drivers.iter().any(|d| DRIVERS.contains(&&**d));
        if !known || drivers.iter().any(|d| d == "vmd") {
            return Err(format!("U-Boot has no driver for the disk's controller ({})", drivers.join(", ")));
        }
        Ok(())
    }

    /// `shim` made the boot code for the psboot.efi here, now in `at`, and how that is read.
    fn code(&self, shim: &[u8], at: &Path) -> Result<(Vec<u8>, String)> {
        let data = read(at)?;
        let file = format!("{}/{OWN}", self.on).replace('/', "\\");
        let option = load::option("psboot", &self.part, &file, &[]);
        let option = option.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let (blocks, path) = (self.blocks(at, &data), self.by_path());
        let mut line = self.dir_option();
        if blocks.is_ok() {
            line.push_str(&format!("\nefi_crc={:x}", crc32(&data)));
        }
        if path.is_ok() {
            line.push_str(&format!("\nbootopt={option}"));
        }
        let how = match (&blocks, &path) {
            (Ok(_), Ok(())) => "by its blocks, else by U-Boot".into(),
            (Ok(_), Err(e)) => format!("by its blocks only: {e}"),
            (Err(e), Ok(())) => format!("by U-Boot only: {e}"),
            (Err(a), Err(b)) => return Err(format!("{}: a BIOS cannot start it: {a}; {b}", self.file().display())),
        };
        let code = boot::code(shim, &line, blocks.ok().as_ref()).map_err(|e| e.to_string())?;
        Ok((code, how))
    }

    /// `data` as the next psboot.efi here, with `shim`: beside the one there, and its boot code made. An error leaves
    /// both as they are.
    pub fn next(self, data: &[u8], shim: &[u8]) -> Result<Next> {
        let own = self.file();
        let same = fs::read(&own).is_ok_and(|b| b == data);
        let there = same && self.blocks(&own, data).is_ok();
        let new = if there { own } else { own.with_extension("efi.new") };
        let mut next = Next { place: self, new, code: vec![], how: String::new(), same };
        if !there {
            // What was removed for it is free once the journal has that: before, ext4 can zero a block of the new file
            // and say nothing (Linux 7.0 on, ea96cb5c4ae3).
            next.place.sync();
            let at = |e: std::io::Error| format!("{}: {e}", next.new.display());
            fs::create_dir_all(next.new.parent().unwrap()).map_err(at)?;
            File::create(&next.new).and_then(|f| f.write_all_at(data, 0).and_then(|()| f.sync_all())).map_err(at)?;
        }
        (next.code, next.how) = next.place.code(shim, &next.new)?;
        Ok(next)
    }

    /// What an update that was cut short left: its psboot.efi.new, and on FAT, between the renames of [`Next::put`],
    /// the psboot.efi the MBR names as psboot.efi.old only.
    pub fn mend(&self) {
        let own = self.file();
        if !own.exists() {
            let _ = fs::rename(own.with_file_name(BEFORE), &own);
        }
        let _ = fs::remove_file(own.with_extension("efi.new"));
    }

    /// psboot.efi.old removed where `short` bytes of room come of it, once the MBR names psboot.efi's blocks. The
    /// bytes that came.
    pub fn drop_old(&self, short: u64) -> u64 {
        let old = self.file().with_file_name(BEFORE);
        let room = fs::metadata(&old).ok().filter(|m| m.nlink() == 1).map_or(0, |m| m.blocks() * 512);
        if room < short || refresh(&self.dir, &[]).is_err() || fs::remove_file(&old).is_err() {
            return 0;
        }
        println!("{}: removed, for room", old.display());
        room
    }

    fn sync(&self) {
        let _ = File::open(&self.dir).map(|f| unsafe { libc::syncfs(f.as_raw_fd()) });
    }

    /// The boot code `code` on the disk, for the psboot.efi that is here now; what was there before is kept for
    /// `remove`.
    fn write(&self, code: &[u8], how: &str) -> Result {
        self.sync();
        let disk = self.open(true)?;
        self.keep(&disk, code.len())?;
        boot::write(&disk, self.sector, code).map_err(|e| self.at(e))?;
        if let Some(n) = boot::activate(&disk).map_err(|e| self.at(e))? {
            let part = root::part_path(&self.disk.to_string_lossy(), n as u32);
            println!("{part}: marked active, as no partition was: some BIOSes start no such disk");
        }
        pin(&self.file(), true);
        println!("{}", self.says(how));
        Ok(())
    }

    /// The boot code from before psboot in [`SECTOR_BEFORE`], for `remove`.
    fn keep(&self, disk: &File, len: usize) -> Result {
        let old = self.dir.join(SECTOR_BEFORE);
        let Some(b) = boot::installed(disk).map_err(|e| self.at(e))? else {
            let now = boot::saved(disk, self.sector, len).map_err(|e| self.at(e))?;
            if fs::read(&old).is_ok_and(|b| boot::cut_short(&now, &b)) {
                return Ok(());
            }
            for n in windows(disk) {
                let part = root::part_path(&self.disk.to_string_lossy(), n);
                println!(
                    "warning: {part} is NTFS: a Windows there starts again after psboot-bios remove, not from psboot"
                );
            }
            return put(&old, &now);
        };
        // Another place's, the first of which has it.
        if let Some(dir) = named(&b).filter(|_| !old.is_file()) {
            match mounted(&dir).and_then(|d| fs::read(d.join("boot-sector.old")).ok()) {
                Some(b) => put(&old, &b)?,
                None => println!(
                    "warning: the boot code from before psboot is in {dir}/boot-sector.old, which psboot-bios remove \
                     needs as {}",
                    old.display()
                ),
            }
        }
        Ok(())
    }

    /// What `install`, `update` and `status` say of the MBR.
    fn says(&self, how: &str) -> String {
        let (disk, file) = (self.disk.display(), self.file());
        let snapshot = self.fs == "btrfs" && self.on.split('/').any(|d| d == ".snapshots");
        let why = "\n  in a snapshot, which it goes on starting after a rollback (platforms' pc/README.md)";
        format!("{disk}: its MBR starts {}, {how}{}", file.display(), if snapshot { why } else { "" })
    }
}

/// A psboot.efi beside the one its disk's MBR starts, or that one, and the boot code for it.
pub struct Next {
    place: Place,
    new: PathBuf,
    code: Vec<u8>,
    how: String,
    /// The one there has the same bytes, in blocks that cannot be read.
    same: bool,
}

impl Next {
    /// In place of the one there, which stays as psboot.efi.old unless it is the same: the MBR names its blocks until
    /// the boot code is written.
    pub fn put(self) -> Result {
        let own = self.place.file();
        let at = |e: std::io::Error| format!("{}: {e}", own.display());
        if self.new != own {
            if own.is_file() {
                pin(&own, false);
                if !self.same {
                    let old = own.with_file_name(BEFORE);
                    let _ = fs::remove_file(&old);
                    // FAT has no links.
                    fs::hard_link(&own, &old).or_else(|_| fs::rename(&own, &old)).map_err(at)?;
                }
            }
            fs::rename(&self.new, &own).inspect_err(|_| self.place.mend()).map_err(at)?;
        }
        self.place.write(&self.code, &self.how)
    }
}

impl Drop for Next {
    fn drop(&mut self) {
        if self.new != self.place.file() {
            let _ = fs::remove_file(&self.new);
        }
    }
}

/// psboot's directory, as boot code names it.
fn named(code: &[u8]) -> Option<String> {
    boot::line(code).split_whitespace().find_map(|w| w.strip_prefix("psboot.dir=").map(String::from))
}

/// The directory [`named`], where its file system is mounted.
fn mounted(dir: &str) -> Option<PathBuf> {
    let (uuid, path) = dir.strip_prefix("PARTUUID=")?.split_once(':')?;
    let mountinfo = fs::read_to_string("/proc/self/mountinfo").ok()?;
    mounts(&mountinfo).find_map(|Mount { at: point, .. }| {
        let p = place(Path::new(&point)).ok().filter(|p| p.partuuid == uuid)?;
        Some(Path::new(&point).join(Path::new(path).strip_prefix(format!("{}/", p.on)).ok()?))
    })
}

/// The NTFS partitions in the MBR of `disk`: a BIOS PC's Windows is on one.
fn windows(disk: &File) -> Vec<u32> {
    let mut b = [0; 512];
    let mbr = disk.read_exact_at(&mut b, 0).map(|()| b).unwrap_or([0; 512]);
    let ntfs = |i: &usize| {
        let p = &mbr[0x1be + 16 * i..][..16];
        let at = u32::from_le_bytes([p[8], p[9], p[10], p[11]]) as u64 * boot::SECTOR;
        let mut name = [0; 8];
        p[4] == 7 && disk.read_exact_at(&mut name, at + 3).is_ok() && name == *b"NTFS    "
    };
    (0..4).filter(ntfs).map(|i| i as u32 + 1).collect()
}

/// `data` as the next psboot.efi at `p`, which its disk's MBR starts, with `shim`, or the one there without any.
pub fn next(p: Place, data: &[u8], shim: &[u8]) -> Result<Next> {
    let have = p.installed().ok_or("the MBR changed meanwhile")?;
    let shim = p.newer_shim(shim, have)?;
    p.next(data, &shim).map_err(|e| format!("{e}: psboot and the boot code stay as they are"))
}

/// The boot code of the disk `dir` is on, where the blocks of the psboot.efi there changed, or the shim, now `shim`.
pub fn refresh(dir: &Path, shim: &[u8]) -> Result {
    let Ok(p) = place(dir) else { return Ok(()) };
    let Some(have) = p.installed().filter(|_| p.file().is_file()) else { return Ok(()) };
    let shim = p.newer_shim(shim, have.clone())?;
    let (code, how) = p.code(&shim, &p.file())?;
    if same(&have, &code) {
        pin(&p.file(), true);
        return Ok(());
    }
    p.write(&code, &how)
}

/// The boot code read from a disk and one to write: the first may end up to 15 bytes later.
fn same(have: &[u8], code: &[u8]) -> bool {
    have.len().abs_diff(code.len()) < 16 && have.iter().zip(code).all(|(a, b)| a == b)
}

/// Before psboot.efi goes from `dir`: the boot code that was there before psboot's.
pub fn undo(dir: &Path, force: bool) -> Result {
    let Ok(p) = place(dir) else { return Ok(()) };
    if p.is_installed() {
        let old = p.dir.join(SECTOR_BEFORE);
        let disk = p.disk.display();
        match fs::read(&old) {
            Ok(b) => boot::restore(&p.open(true)?, p.sector, &b).map_err(|e| p.at(e))?,
            Err(_) if force => println!("warning: {disk}'s MBR still starts psboot"),
            Err(e) => {
                let old = old.display();
                return Err(format!(
                    "{old}: {e}: install another boot loader on {disk} first (--force: remove anyway)"
                ));
            }
        }
        if fs::remove_file(&old).is_ok() {
            println!("{disk}: the boot code from before psboot");
        }
    }
    pin(&p.file(), false);
    Ok(())
}

/// What `status` says of the disk `dir` is on: whether that is of the psboot in `dir`, the disk, the line. Nothing
/// where `install` puts none, an error if the user `named` it.
pub fn status(dir: &Path, named: bool) -> Result<Option<(bool, PathBuf, String)>> {
    if !named && part_of(dir).is_err() {
        return Ok(None);
    }
    let p = place(dir)?;
    let Some(have) = p.installed() else { return Ok(p.elsewhere().map(|l| (false, p.disk, l))) };
    let how = match p.code(&have, &p.file()) {
        Ok((code, how)) if same(&have, &code) => how,
        Ok(_) => "but not as it is there now: psboot-bios update".into(),
        Err(e) => e,
    };
    let line = p.says(&how);
    Ok(Some((true, p.disk, line)))
}

/// The devices of the btrfs on the partition `n` of `disk`.
fn devices(disk: &Path, n: u32) -> usize {
    let name = root::part_path(&disk.to_string_lossy(), n);
    let name = Path::new(&name).file_name().unwrap_or_default().to_owned();
    let all = fs::read_dir("/sys/fs/btrfs").into_iter().flatten().flatten().map(|d| d.path().join("devices"));
    let mine = all.filter(|d| d.join(&name).exists()).find_map(|d| fs::read_dir(d).ok());
    mine.map_or(1, |d| d.count())
}

/// A file's blocks on its partition: their size, and each one's number.
fn fibmap(f: &File, len: usize) -> std::io::Result<(u32, Vec<u64>)> {
    const FIBMAP: u32 = 1;
    const FIGETBSZ: u32 = 2;
    let ask = |what: u32, n: &mut libc::c_int| match unsafe { libc::ioctl(f.as_raw_fd(), what as _, n) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    };
    let mut size = 0;
    ask(FIGETBSZ, &mut size)?;
    if size < boot::SECTOR as i32 {
        return Err(std::io::Error::other(format!("{size} bytes each")));
    }
    let blocks = (0..len.div_ceil(size as usize)).map(|i| {
        let mut n = i as libc::c_int;
        ask(FIBMAP, &mut n)?;
        // None: a hole, or one shared with another file.
        if n == 0 { Err(std::io::Error::other("one is nowhere")) } else { Ok(n as u32 as u64) }
    });
    Ok((size as u32, blocks.collect::<std::io::Result<_>>()?))
}

/// The immutable flag on psboot.efi, so that neither a defragmenter nor a copy over it moves or changes the blocks
/// the MBR knows; as extlinux does with ldlinux.sys. Not all file systems have it.
fn pin(p: &Path, on: bool) {
    const GET: u32 = 0x8008_6601;
    const SET: u32 = 0x4008_6602;
    const IMMUTABLE: libc::c_int = 0x10;
    let Ok(f) = File::open(p) else { return };
    let mut flags: libc::c_int = 0;
    unsafe {
        if libc::ioctl(f.as_raw_fd(), GET as _, &mut flags) != 0 || (flags & IMMUTABLE != 0) == on {
            return;
        }
        flags ^= IMMUTABLE;
        libc::ioctl(f.as_raw_fd(), SET as _, &flags);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raid_that_starts_as_its_disks_do() {
        let sys = std::env::temp_dir().join(format!("psboot-bios-md-{}", std::process::id()));
        fs::create_dir_all(&sys).unwrap();
        assert!(starts_a_disk(&sys));
        fs::create_dir_all(sys.join("md")).unwrap();
        for (level, version, starts) in [
            ("raid1", "1.0", true),
            ("raid1", "0.90", true),
            ("raid1", "external:/md127/0", true),
            ("raid1", "1.2", false),
            ("raid0", "1.0", false),
        ] {
            fs::write(sys.join("md/level"), format!("{level}\n")).unwrap();
            fs::write(sys.join("md/metadata_version"), format!("{version}\n")).unwrap();
            assert_eq!(starts_a_disk(&sys), starts, "{level} {version}");
        }
        fs::write(sys.join("md/level"), "raid1").unwrap();
        fs::create_dir_all(sys.join("slaves/sda")).unwrap();
        assert!(starts_a_disk(&sys));
        fs::create_dir_all(sys.join("slaves/sdb1/partition")).unwrap();
        assert!(!starts_a_disk(&sys), "of partitions");
        fs::remove_dir_all(&sys).unwrap();
    }

    #[test]
    fn status_has_nothing_to_say_of_what_is_on_no_partition() {
        assert_eq!(status(Path::new("/proc"), false), Ok(None));
        assert!(status(Path::new("/proc"), true).unwrap_err().contains("not on a partition"));
    }

    #[test]
    fn boot_code_read_back_is_the_same() {
        let code = vec![1; 100];
        assert!(same(&[&code[..], &[0; 12]].concat(), &code));
        assert!(!same(&[&code[..], &[0; 16]].concat(), &code));
        assert!(!same(&[&code[..99], &[2]].concat(), &code));
    }

    /// A loop disk with an MBR and ext4 on its one partition, of `mib` MiB, mounted.
    struct Loop {
        img: PathBuf,
        dev: String,
        at: PathBuf,
    }

    fn run(cmd: &str, args: &[&str]) -> String {
        let o = std::process::Command::new(cmd).args(args).output().unwrap();
        assert!(o.status.success(), "{cmd} {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    impl Loop {
        fn new(mib: u32) -> Loop {
            let at = std::env::temp_dir().join(format!("psboot-bios-loop-{mib}-{}", std::process::id()));
            fs::create_dir_all(&at).unwrap();
            let img = at.with_extension("img");
            let f = File::create(&img).unwrap();
            f.set_len((mib as u64 + 1) << 20).unwrap();
            f.write_all_at(&[b'G'; 0x1b8], 0).unwrap();
            f.write_all_at(&[b'C'; 2047 * 512], 512).unwrap();
            f.write_all_at(&[0x83, 0, 0, 0, 0, 8, 0, 0], 0x1c2).unwrap();
            f.write_all_at(&(mib << 11).to_le_bytes(), 0x1ca).unwrap();
            f.write_all_at(&[0x55, 0xaa], 0x1fe).unwrap();
            let dev = run("losetup", &["-f", "--show", img.to_str().unwrap()]);
            let d = Loop { img, dev, at };
            run("partx", &["-a", &d.dev]);
            let part = format!("{}p1", d.dev);
            run("mkfs.ext4", &["-q", &part]);
            run("mount", &[&part, d.at.to_str().unwrap()]);
            d
        }

        fn start(&self) -> Vec<u8> {
            run("sync", &[]);
            fs::read(&self.dev).unwrap()[..1 << 20].to_vec()
        }

        /// What the MBR's code would read as psboot.efi.
        fn starts(&self) -> Vec<u8> {
            let code = place(&self.at).unwrap().on_disk().unwrap();
            let n = |at: usize, len: usize| code[at..at + len].iter().rev().fold(0, |n, b| n << 8 | *b as u64);
            let extents = (0..42).map(|i| (n(2048 + 12 * i, 8), n(2056 + 12 * i, 4) as u32)).filter(|e| e.1 != 0);
            App { size: n(0x21c, 4) as u32, extents: extents.collect() }.read(Path::new(&self.dev)).unwrap()
        }
    }

    impl Drop for Loop {
        fn drop(&mut self) {
            for (cmd, arg) in [("umount", self.at.to_str().unwrap()), ("partx", "-d"), ("losetup", "-d")] {
                let dev = (cmd != "umount").then_some(&self.dev);
                let _ = std::process::Command::new(cmd).arg(arg).args(dev).status();
            }
            let _ = (fs::remove_file(&self.img), fs::remove_dir(&self.at));
        }
    }

    fn shim_of(len: usize, fill: u8) -> Vec<u8> {
        let mut s = vec![fill; len];
        s[0x100..0x11c].copy_from_slice(b"psboot: cannot read the shim");
        s[0x1b0..0x1b8].fill(0);
        s[0x1f1] = 5;
        s[0x1f4..0x1f8].copy_from_slice(&((len as u32 - 3072) / 16).to_le_bytes());
        s[0x1fe..0x200].copy_from_slice(&[0x55, 0xaa]);
        s
    }

    #[test]
    #[ignore = "needs root, losetup and ext4"]
    fn the_mbr_starts_a_whole_psboot_efi_at_each_step() {
        let d = Loop::new(62);
        let before = d.start();
        let (own, old) = (d.at.join(OWN), d.at.join(OWN).with_file_name(BEFORE));
        let (v1, v2, v3) = (vec![1; 3 << 20], vec![2; 3 << 20], vec![3; 2 << 20]);
        let shim = shim_of(800 << 10, 7);
        place(&d.at).unwrap().next(&v1, &shim).unwrap().put().unwrap();
        assert!(started(&d.at).is_some() && d.starts() == v1);

        // Up to the boot code, the MBR has the blocks of the one before.
        let beside = place(&d.at).unwrap().next(&v2, &shim).unwrap();
        assert!(d.starts() == v1 && read(&own).unwrap() == v1);
        drop(beside);
        assert_eq!(fs::read_dir(own.parent().unwrap()).unwrap().count(), 1, "nothing left of it");
        let was = place(&d.at).unwrap().on_disk().unwrap();
        place(&d.at).unwrap().next(&v2, &shim).unwrap().put().unwrap();
        assert!(d.starts() == v2 && read(&own).unwrap() == v2 && read(&old).unwrap() == v1);
        boot::write(&File::options().read(true).write(true).open(&d.dev).unwrap(), 512, &was).unwrap();
        assert!(d.starts() == v1, "its blocks are psboot.efi.old's");

        // A shim with no room: the one there, for the new psboot.efi.
        next(started(&d.at).unwrap(), &v3, &shim_of(2 << 20, 9)).unwrap().put().unwrap();
        assert!(d.starts() == v3 && place(&d.at).unwrap().on_disk().unwrap()[4096..] == shim[4096..]);

        // The same one again, whose blocks cannot be read, here for a hole: psboot.efi.old stays.
        let v4 = [&v3[..], &[0; 8192]].concat();
        place(&d.at).unwrap().next(&v4, &shim).unwrap().put().unwrap();
        pin(&own, false);
        fs::write(&own, &v3).unwrap();
        File::options().write(true).open(&own).unwrap().set_len(v4.len() as u64).unwrap();
        let again = place(&d.at).unwrap().next(&v4, &shim).unwrap();
        assert!(again.same && again.new != own);
        again.put().unwrap();
        assert!(d.starts() == v4 && read(&own).unwrap() == v4 && read(&old).unwrap() == v3);
        place(&d.at).unwrap().next(&v3, &shim).unwrap().put().unwrap();

        // Installed again after an install that ended before the MBR.
        File::options().write(true).open(&d.dev).unwrap().write_all_at(&[b'G'; 0x1b8], 0).unwrap();
        place(&d.at).unwrap().next(&v3, &shim).unwrap().put().unwrap();
        // Then in another directory, whose removal brings back what was there before both.
        let (sub, space) = (d.at.join("sub"), d.at.join("my sub"));
        fs::create_dir(&space).unwrap();
        assert!(place(&space).unwrap().check(&shim).unwrap_err().ends_with("my sub: a space in its path"));
        fs::remove_dir(&space).unwrap();
        fs::create_dir(&sub).unwrap();
        place(&sub).unwrap().next(&v1, &shim).unwrap().put().unwrap();
        assert!(started(&d.at).is_none() && status(&d.at, true).unwrap().unwrap().2.ends_with(":/sub/psboot"));
        undo(&sub, false).unwrap();
        assert!(d.start() == before);
    }

    #[test]
    #[ignore = "needs root, losetup and ext4"]
    fn updates_go_on_with_room_for_two_and_after_a_cut() {
        let d = Loop::new(34);
        let (own, src) = (d.at.join(OWN), d.at.with_extension("efi"));
        let (old, new) = (own.with_file_name(BEFORE), own.with_file_name("psboot.efi.new"));
        let pad = "x".repeat(12 << 20);
        let v = |v: &str| crate::tests::efi(&[(psboot_core::version::VERSION, v), (".pad", &pad)]);
        let o = Opts { esp: Some(d.at.clone()), ..Default::default() };
        let to = |b: &[u8]| {
            fs::write(&src, b).unwrap();
            crate::update(&o, src.to_str(), &[])
        };
        let all = ["0.2.0", "0.2.1", "0.2.2", "0.2.3", "0.2.4", "0.2.5"].map(v);
        place(&d.at).unwrap().next(&all[0], &shim_of(800 << 10, 7)).unwrap().put().unwrap();
        let updated = |i: usize| {
            to(&all[i]).unwrap();
            assert!(d.starts() == all[i] && read(&own).unwrap() == all[i] && read(&old).unwrap() == all[i - 1], "{i}");
        };
        let mbr = || File::options().read(true).write(true).open(&d.dev).unwrap();
        updated(1);
        updated(2);

        // Cut before the boot code: psboot.efi.old goes only once the MBR names psboot.efi.
        let was = place(&d.at).unwrap().on_disk().unwrap();
        updated(3);
        boot::write(&mbr(), 512, &was).unwrap();
        assert!(d.starts() == all[2]);
        assert!(started(&d.at).unwrap().drop_old(1) > 0 && !old.exists() && d.starts() == all[3]);
        updated(4);

        // Cut between FAT's renames, then with psboot.efi.new written, or in part.
        pin(&own, false);
        fs::rename(&own, &old).unwrap();
        fs::write(&new, &all[5][..100]).unwrap();
        assert!(d.starts() == all[4]);
        to(&all[4]).unwrap();
        assert!(d.starts() == all[4] && read(&own).unwrap() == all[4] && !new.exists());
        fs::write(&new, &all[5]).unwrap();
        updated(5);

        // What does not fit without psboot.efi.old either leaves it.
        let big = crate::tests::efi(&[(psboot_core::version::VERSION, "0.2.6"), (".pad", &pad.repeat(3))]);
        assert!(to(&big).unwrap_err().ends_with("nothing written"));
        assert!(d.starts() == all[5] && read(&old).unwrap() == all[4]);
        fs::remove_file(&src).unwrap();
    }
}
