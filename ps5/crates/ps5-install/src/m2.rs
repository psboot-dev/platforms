//! The M.2 SSD: its partition table (init) and an install onto it.
use crate::{DEVICE_WAIT, keep_cmdline, own_kernel, set_root_arg, shipped_boot_files};
use ps5_platform::gpt::{self, Entry, Layout, PS5_START, PS5_TAIL};
use ps5_platform::root::{M2_DISK, M2_ESP, M2_ROOT, disk_of, is_m2};
use ps5_platform::{boot_files, cmdline, fat_dir, is_ps5};
use psboot_install::cancel_point;
use psboot_install::{
    BLKRRPART, Dev, Res, confirm, dev_name, log, mounted, open, part_path, sysfs, wait_for, with_mounted,
};
use psboot_install::{Root, image_psboot};
use psboot_install::{Target, fs_on, signature_at, unfinished};
use psboot_install::{config, test_hook as hook};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{FileExt, FileTypeExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

/// The ESP after the root: psboot's boot files, and the composefs backend's kernels and entries.
const ESP_SECTORS: u64 = 2048 * 1024;
/// The least room for the root.
const ROOT_MIN_SECTORS: u64 = 4 * 2048 * 1024;
/// How long `auto` waits before it erases the SSD for its first install, and how often it says so.
const ERASE_DELAY: Duration = Duration::from_secs(30);
const ERASE_NOTICE: Duration = Duration::from_secs(5);

/// Where the boot files go after an M.2 SSD install.
#[derive(Clone)]
pub enum Fat {
    /// The FAT partition, which has to be mounted here.
    Mounted(PathBuf),
    /// A directory standing in for it.
    Dir(PathBuf),
    /// No FAT partition: stage-1's installer, booted from /data.
    None,
}

impl Fat {
    /// The FAT partition where Linux mounts it ([`fat_dir`]), unless PSBOOT_INSTALL_EFI names a directory or
    /// `none` (the tests).
    pub fn from_env() -> Fat {
        match hook("EFI") {
            None => Fat::Mounted(fat_dir()),
            Some(n) if n == "none" => Fat::None,
            Some(d) => Fat::Dir(d.into()),
        }
    }
}

/// The M.2 SSD, unless one is named: on a PS5 only, where it is the one NVMe disk.
pub fn disk_path() -> Res<String> {
    match &config().disk {
        Some(d) => Ok(d.clone()),
        None if is_ps5() => Ok(M2_DISK.into()),
        None => Err("this is not a PS5: name the disk with --disk".into()),
    }
}

/// Whether `name`, the M.2 SSD or a partition of it, is to be read-only: in a distribution's live image, by the
/// kernel's command line, unless the SSD is shown without PS5 OS's areas. The image's installer would take it for an
/// empty one and erase them.
pub fn kept_from_live(name: &str, cmdline: &str) -> bool {
    is_m2(name) && live(cmdline) && !gpt::shown_plain(&disk_of(name))
}

/// Fedora's and Anaconda's own, Ubuntu's and Debian's, Arch's, and those that name the file an image is in. Ubuntu's
/// menus have `---` alone: its installers write what follows it to the installed system's command line, not the word.
fn live(cmdline: &str) -> bool {
    const LIVE_KEYS: [&str; 6] =
        ["root=live:", "inst.stage2=", "archisobasedir=", "iso-scan/filename=", "findiso=", "img_loop="];
    let is = |a: &str| {
        matches!(a, "rd.live.image" | "boot=casper" | "boot=live" | "---") || LIVE_KEYS.iter().any(|k| a.starts_with(k))
    };
    cmdline.split_ascii_whitespace().any(is)
}

pub fn part(n: u32) -> Res<String> {
    Ok(part_path(&disk_path()?, n))
}

/// The SSD, whatever is on it.
fn open_ssd(write: bool) -> Res<Dev> {
    let path = disk_path()?;
    let d = open(&path, "is the M.2 SSD in?", write)?;
    if d.block && sysfs(&path, "queue/logical_block_size").as_deref() != Some("512") {
        return Err(format!("{path} does not have 512-byte sectors"));
    }
    if d.size / 512 < PS5_START + ROOT_MIN_SECTORS + PS5_TAIL + 2 {
        return Err(format!("{path} is too small"));
    }
    Ok(d)
}

/// The SSD with its partitions.
pub fn open_disk() -> Res<Dev> {
    let d = open_ssd(false)?;
    match gpt::plain(&d.f) {
        true => Ok(d),
        false => Err(format!("{}: {}", disk_path()?, no_table(&d.f, d.size / 512))),
    }
}

/// Why an SSD of `sectors` that is shown whole has no partitions.
pub fn no_table(f: &File, sectors: u64) -> &'static str {
    gpt::unread(f, sectors).unwrap_or(
        "it has no partition table yet, which `ps5-install init` (in psboot's shell, or with sudo in a running Linux) \
         makes",
    )
}

/// The sectors of the SSD between PS5 OS's areas, and where the first is on the disk as the kernel shows it.
fn between(d: &Dev) -> (u64, u64) {
    match gpt::plain(&d.f) {
        true => (d.size / 512, 0),
        false => (d.size / 512 - PS5_START - PS5_TAIL, PS5_START),
    }
}

fn zeros(f: &File, off: u64, len: u64) -> Res<bool> {
    let mut buf = vec![0; 1 << 20];
    for at in (off..off + len).step_by(buf.len()) {
        let n = (off + len - at).min(buf.len() as u64) as usize;
        f.read_exact_at(&mut buf[..n], at).map_err(|e| format!("read: {e}"))?;
        if buf[..n].iter().any(|&b| b != 0) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn guid() -> Res<String> {
    let mut g = [0; 16];
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut g)).map_err(|e| format!("/dev/urandom: {e}"))?;
    g[7] = g[7] & 0x0f | 0x40;
    g[8] = g[8] & 0x3f | 0x80;
    Ok(gpt::guid(&g))
}

/// Where init puts the root and the ESP after it on an SSD with `sectors` between PS5 OS's areas: first, last LBA of
/// the root, last of the ESP.
pub fn layout(sectors: u64) -> (u64, u64, u64) {
    let t = table(sectors, "");
    let start = t.first_usable.div_ceil(2048) * 2048;
    let esp_end = (t.last_usable + 1) / 2048 * 2048 - 1;
    (start, esp_end - ESP_SECTORS, esp_end)
}

fn table(sectors: u64, disk_guid: &str) -> Layout {
    Layout::new(512, 0, sectors - 1, 128, disk_guid)
}

/// The GPT of a disk of `sectors`, written on `f` from the sector `start` on, the backup first.
pub fn write_table(f: &File, start: u64, sectors: u64, parts: &[Entry], disk_guid: &str) -> io::Result<()> {
    // As on a disk of its own, in memory, which has only what is written.
    let fd = unsafe { libc::memfd_create(c"gpt".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let disk = unsafe { File::from_raw_fd(fd) };
    disk.set_len(sectors * 512)?;
    gpt::write(&disk, &table(sectors, disk_guid), parts)?;
    // The entries and a header; the primary's after its protective MBR.
    for (lba, n) in [(sectors - 33, 33), (0, 34)] {
        let mut b = vec![0; n * 512];
        disk.read_exact_at(&mut b, lba * 512)?;
        f.write_all_at(&b, (start + lba) * 512)?;
        f.sync_all()?;
    }
    Ok(())
}

fn entry(n: u32, kind: &str, uuid: String, first_lba: u64, last_lba: u64, name: &str) -> Entry {
    Entry { n, kind: kind.into(), uuid, name: name.into(), first_lba, last_lba, attrs: 0 }
}

/// The SSD opened as init opens it, refused as init refuses it before it writes.
fn init_ready(write: bool) -> Res<Dev> {
    let path = disk_path()?;
    let d = open_ssd(write)?;
    if d.block && dev_name(&path).is_some_and(|n| is_m2(&n)) && sysfs(&path, "ps5_plain").is_none() {
        return Err(format!("this kernel does not show {path} without PS5 OS's areas; not changing it"));
    }
    // Never formatted by PS5 OS: it would ask to, erasing this.
    if !gpt::plain(&d.f) && zeros(&d.f, 0, PS5_START * 512)? && zeros(&d.f, d.size - PS5_TAIL * 512, PS5_TAIL * 512)? {
        return Err(format!("{path} looks blank. Format it in PS5 OS first: Settings > Storage > M.2 SSD Storage."));
    }
    Ok(d)
}

/// [`gpt::m2_root`] for the disk at `path`.
fn has_root(path: &str) -> Res<bool> {
    let size = File::open(path).and_then(|mut f| Ok((f.seek(SeekFrom::End(0))?, f)));
    let (size, f) = size.map_err(|e| format!("{path}: {e}"))?;
    gpt::m2_root(&f, size / 512, gpt::plain(&f), signature_at).map_err(|e| format!("{path}: {e}"))
}

pub fn init(yes: bool) -> Res {
    init_as(yes, false, true)?;
    log("done: start PS5 OS once; if it asks to format the M.2 SSD, do not, the SSD cannot be used this way");
    log("then start Linux from the USB drive again and run: sudo ps5-install install");
    Ok(())
}

/// [`init`] without the root, on an SSD with no Linux partition, for a person to divide: asked as init asks, and the
/// ESP is formatted.
pub fn init_empty(yes: bool) -> Res {
    init_as(yes, true, false)?;
    let esp = esp()?;
    wait_for(DEVICE_WAIT, || Path::new(&esp).exists());
    let o = Command::new("mkfs.vfat").arg(&esp).output().map_err(|e| format!("mkfs.vfat: {e}"))?;
    match o.status.success() {
        true => Ok(()),
        false => Err(format!("mkfs.vfat {esp}: {}", String::from_utf8_lossy(&o.stderr).trim())),
    }
}

/// The partitions init makes: the root, unless a person makes it, and the ESP.
pub fn parts(sectors: u64, root: bool) -> Res<Vec<Entry>> {
    let (start, end, esp_end) = layout(sectors);
    let mut v = vec![entry(2, gpt::ESP, guid()?, end + 1, esp_end, M2_ESP)];
    if root {
        v.insert(0, entry(1, gpt::ROOT_X86_64, guid()?, start, end, M2_ROOT));
    }
    Ok(v)
}

/// [`init`]; with `first`, only while the SSD still has no Linux partition, looked for through the handle that
/// writes the table; without the `root`, only the ESP is made.
fn init_as(yes: bool, first: bool, root: bool) -> Res {
    let path = disk_path()?;
    let d = init_ready(true)?;
    let (sectors, from) = between(&d);
    if first && gpt::m2_root(&d.f, d.size / 512, gpt::plain(&d.f), signature_at).map_err(|e| format!("{path}: {e}"))? {
        return Err(format!("{path} has a Linux partition now; not erasing it"));
    }
    let (start, end, esp_end) = layout(sectors);
    let model = sysfs(&path, "device/model").map(|m| format!(" ({m})")).unwrap_or_default();
    log(&format!("{path}{model} {} GiB", d.size >> 30));
    if root {
        log(&format!("partition 1: LBA {start}..{end} ({} GiB), named {M2_ROOT}", (end - start + 1) >> 21));
    }
    log(&format!("partition 2: LBA {}..{esp_end} ({} GiB), the ESP, named {M2_ESP}", end + 1, ESP_SECTORS >> 21));
    confirm(yes, &format!("This erases what PS5 OS stored on {path} (games, apps) and Linux on it, if any."))?;
    let parts = parts(sectors, root)?;
    // No file system from before in partitions at the same sectors.
    for lba in [start, end + 1] {
        d.f.write_all_at(&vec![0; 1 << 20], (from + lba) * 512).map_err(|e| format!("{path}: {e}"))?;
    }
    write_table(&d.f, from, sectors, &parts, &guid()?).map_err(|e| format!("{path}: {e}"))?;
    if d.block {
        drop(d);
        read_again(&path)?;
    }
    Ok(())
}

/// Has the kernel show the SSD without PS5 OS's areas, and take the partitions of the table written on it.
fn read_again(path: &str) -> Res {
    // The kernel leaves a disk that is open as it is, as udev has this one for a moment after the write.
    let shown = wait_for(DEVICE_WAIT, || {
        let whole = sysfs(path, "ps5_plain").as_deref() == Some("0");
        if whole && let Some(name) = dev_name(path) {
            let _ = fs::write(format!("/sys/class/block/{name}/device/rescan_controller"), "1");
        }
        !whole
    });
    let read = || File::open(path).is_ok_and(|f| unsafe { libc::ioctl(f.as_raw_fd(), BLKRRPART) } == 0);
    match shown && read() {
        true => Ok(()),
        false => Err(format!("{path} has its new partition table, which the kernel did not read; restart to go on")),
    }
}

/// The ESP init makes: psboot's boot files, and the composefs backend's kernels and entries.
pub fn esp() -> Res<String> {
    let disk = disk_path()?;
    gpt::m2_esp(&gpt::table(Path::new(&disk), 512)).map(|n| part_path(&disk, n)).ok_or_else(|| {
        format!("{disk} has no ESP after the root; init makes one (and erases the SSD): sudo ps5-install init")
    })
}

/// The partition's GPT name.
fn part_name(part: &str) -> Option<String> {
    sysfs(part, "uevent")?.lines().find_map(|l| l.strip_prefix("PARTNAME=").map(str::to_string))
}

/// Partition 1 holds nothing to keep: no file system, or a root whose install did not finish.
fn unfinished_root(part: &str) -> Res {
    match fs_on(part) {
        (t, l) if unfinished(t, &l) => Ok(()),
        (t, l) => Err(format!("{part} has a {t} file system labelled '{l}'; not touching it")),
    }
}

/// The image's psboot onto the FAT partition, and the root in its cmdline.txt; returns that line. An image without
/// psboot (one that boots the platform kernel) keeps the FAT's.
fn fat_files(efi: &Path, dir: &Path, root: &Root) -> Res<String> {
    match image_psboot(dir) {
        Ok(psboot) => {
            log(&format!("FAT partition: the image's psboot, {}=LABEL={}", cmdline::ROOT, root.label));
            shipped_boot_files(efi, &psboot)?;
        }
        Err(e) if boot_files(efi).is_some() => log(&format!("FAT partition: its own psboot stays ({e})")),
        Err(e) => return Err(e),
    }
    set_root_arg(efi, &root.label)
}

/// The image's psboot onto the ESP after the root, `esp`, with the root labelled `label` (else the default) in its
/// cmdline.txt: the installed system mounts that ESP and updates its psboot, and stage-1 started from elsewhere boots
/// the root through it. An image without psboot leaves it as the method made it.
pub fn esp_files(esp: &str, tree: &Path, label: Option<&str>) -> Res {
    let psboot = match image_psboot(tree) {
        Ok(p) => p,
        Err(e) => {
            log(&format!("{esp}: no psboot for it ({e})"));
            return Ok(());
        }
    };
    log(&format!("{esp}: the image's psboot"));
    with_mounted(esp, |m| {
        shipped_boot_files(m, &psboot)?;
        match label {
            Some(l) => set_root_arg(m, l).map(drop),
            None => keep_cmdline(m),
        }?;
        own_kernel(m);
        Ok(())
    })
}

/// The M.2 SSD's partition 1, or the one config names. Its boot files go to fat.
pub struct M2 {
    fat: Fat,
    line: String,
    /// The SSD has no Linux partition yet: `prepare` erases it, as `init` does.
    erase: bool,
}

impl M2 {
    pub fn new(fat: Fat) -> M2 {
        M2 { fat, line: String::new(), erase: false }
    }
}

impl Target for M2 {
    fn name(&self) -> &'static str {
        M2_ROOT
    }

    fn find(&mut self, _image: &str, _root: &Root) -> Res {
        let (disk, part) = (disk_path()?, part(1)?);
        if !wait_for(DEVICE_WAIT, || Path::new(&disk).exists()) {
            return Err(format!("no M.2 SSD ({disk})"));
        }
        if !has_root(&disk)? {
            init_ready(false).map_err(|e| format!("could not partition the SSD: {e}"))?;
            log("the M.2 SSD has no Linux partition yet: it is erased once the image and the runtime are found");
            self.erase = true;
            return Ok(());
        }
        if !wait_for(DEVICE_WAIT, || Path::new(&part).exists()) {
            return Err(format!("{disk} has a Linux partition, but there is no {part}; not touching it"));
        }
        unfinished_root(&part)?;
        esp()?;
        log(&format!("{part} holds an install that did not finish; installing again"));
        Ok(())
    }

    fn prepare(&mut self, image: &str, _root: &Root) -> Res {
        if !self.erase {
            return Ok(());
        }
        let part = part(1)?;
        log("the M.2 SSD has no Linux partition yet.");
        log(&format!("It will be ERASED for {image}: games and apps PS5 OS keeps on it too."));
        let mut left = ERASE_DELAY;
        while !left.is_zero() {
            log(&format!("erasing in {} s; turn the PS5 off to keep the SSD as it is", left.as_secs()));
            sleep(ERASE_NOTICE);
            left = left.saturating_sub(ERASE_NOTICE);
        }
        cancel_point()?;
        init_as(true, true, true).map_err(|e| format!("could not partition the SSD: {e}"))?;
        wait_for(DEVICE_WAIT, || Path::new(&part).exists());
        Ok(())
    }

    fn open_root(&self, _root: &Root) -> Res<(String, Dev, Option<String>)> {
        let (part, esp) = match config().part.clone() {
            Some(p) => (p, None),
            None => {
                open_disk()?;
                (part(1)?, Some(esp()?))
            }
        };
        if fs::metadata(&part).is_ok_and(|m| m.file_type().is_block_device())
            && part_name(&part).is_none_or(|n| n != M2_ROOT)
        {
            return Err(format!("{part} is not the partition ps5-install init makes. Run: sudo ps5-install init"));
        }
        let p = open(&part, "run: sudo ps5-install init", true)?;
        if let Fat::Mounted(d) = &self.fat
            && !mounted(d)
        {
            return Err(format!("the FAT partition is not mounted at {}", d.display()));
        }
        Ok((part, p, esp))
    }

    fn parts(&self) -> Vec<String> {
        disk_path().into_iter().chain(config().part.clone()).collect()
    }

    /// The FAT's, and the M.2 SSD's ESP's unless the root is a partition config names.
    fn boot_files(&mut self, dir: &Path, root: &Root) -> Res {
        if let Fat::Mounted(efi) | Fat::Dir(efi) = &self.fat {
            self.line = fat_files(efi, dir, root)?;
        }
        if config().part.is_none() {
            esp_files(&esp()?, dir, Some(&root.label))?;
        }
        Ok(())
    }

    fn done(&self, root: &Root) {
        if let Fat::None = self.fat {
            log("done");
            return;
        }
        unsafe { libc::sync() };
        println!("{}", self.line);
        log("done: reboot to start from the M.2 SSD");
        let arg = format!("{}=LABEL={}", cmdline::ROOT, root.label);
        log(&format!("to start from the USB drive again, remove {arg} from cmdline.txt on the FAT partition"));
        log("to start without it, start from the SSD once, then run the payload's \"Keep the Linux on the M.2 SSD\"");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_image_does_not_write_to_the_ssd() {
        for line in [
            "root=live:CDLABEL=Fedora-WS-Live-45 rd.live.image quiet",
            // Ubuntu's loopback.cfg and grub.cfg, desktop and server.
            "iso-scan/filename=/isos/ubuntu-26.04.1-desktop-amd64.iso --- quiet splash",
            "--- quiet splash",
            "iso-scan/filename=/isos/ubuntu-24.04.5-live-server-amd64.iso --- console=tty0",
            "---",
            "boot=casper quiet splash --",
            "boot=live components findiso=/isos/debian.iso",
            "archisobasedir=arch img_dev=UUID=1 img_loop=/isos/arch.iso",
            "inst.stage2=hd:LABEL=AlmaLinux-10-3-x86_64-dvd",
        ] {
            assert!(live(line), "{line}");
        }
        for line in [
            "root=UUID=1 ro rootflags=subvol=root boot=UUID=2 rhgb quiet",
            "BOOT_IMAGE=/boot/vmlinuz-7.0.0-14-generic root=UUID=1 ro quiet splash crashkernel=2G-4G:320M",
            "root=LABEL=ps5root-m2 rw ostree=/ostree/boot.1/default/0/0 psboot.counted=x",
            "root=UUID=1 rw composefs=0123",
            include_str!("../../../platform/cmdline"),
        ] {
            assert!(!live(line), "{line}");
        }
        // One whose kernel does not tell how it shows it.
        assert!(kept_from_live("nvme9n9p1", "---") && !kept_from_live("sda", "---") && !kept_from_live("nvme9n9", ""));
    }

    fn image(name: &str) -> (PathBuf, File) {
        let img = std::env::temp_dir().join(format!("ps5-m2-{name}-{}.img", std::process::id()));
        let f = File::options().read(true).write(true).create(true).truncate(true).open(&img).unwrap();
        f.set_len(SIZE).unwrap();
        (img, f)
    }

    const SIZE: u64 = 8 << 30;
    /// Between PS5 OS's areas.
    const SECTORS: u64 = SIZE / 512 - PS5_START - PS5_TAIL;

    fn g(n: u8) -> String {
        format!("01234567-89ab-4def-8123-4567890000{n:02x}")
    }

    /// The same bytes between PS5 OS's areas of a whole SSD as on a disk of its own, and nothing in the areas.
    #[test]
    fn the_table_between_ps5_oss_areas() {
        let ((img, whole), (inner, disk)) = (image("whole"), image("inner"));
        disk.set_len(SECTORS * 512).unwrap();
        assert_eq!((SECTORS, layout(SECTORS)), (16_677_456, (2048, 14_579_711, 16_676_863)));
        let parts = parts(SECTORS, true).unwrap();
        write_table(&whole, PS5_START, SECTORS, &parts, &g(0)).unwrap();
        gpt::write(&disk, &table(SECTORS, &g(0)), &parts).unwrap();
        let read = |f: &File, lba: u64, n: usize| {
            let mut b = vec![0; n * 512];
            f.read_exact_at(&mut b, lba * 512).unwrap();
            b
        };
        for (lba, n) in [(0, 2048), (SECTORS - 2048, 2048)] {
            assert!(read(&whole, PS5_START + lba, n) == read(&disk, lba, n), "LBA {lba}");
        }
        assert_eq!(gpt::both(&disk, 512).unwrap().1, parts);
        assert!(zeros(&whole, 0, PS5_START * 512).unwrap());
        assert!(zeros(&whole, SIZE - PS5_TAIL * 512, PS5_TAIL * 512).unwrap());
        assert!(gpt::plain(&disk) && !gpt::plain(&whole));
        for p in [img, inner] {
            let _ = fs::remove_file(p);
        }
    }

    /// The disk's tables say whether Linux is on it; one that fails its checks, one the kernel does not read, or a disk
    /// that is not read, does not say there is none.
    #[test]
    fn a_linux_root_is_looked_for_on_the_disk() {
        let (img, f) = image("root");
        let root_in = |f: &File, sectors| gpt::m2_root(f, sectors, gpt::plain(f), signature_at);
        let refused = |sectors, why: &str| {
            let e = root_in(&f, sectors).unwrap_err();
            assert!(e.contains(why) && e.contains("ps5-install init, in psboot's shell"), "{e}");
        };
        let all = SIZE / 512;
        assert_eq!(root_in(&f, all), Ok(false), "no table");
        let unread = File::options().write(true).open(&img).unwrap();
        assert!(root_in(&unread, all).unwrap_err().starts_with("read: "));
        // Between PS5 OS's areas of an SSD shown whole: written since, or an older psboot's; the backup says it too.
        write_table(&f, PS5_START, SECTORS, &parts(SECTORS, true).unwrap(), &g(0)).unwrap();
        refused(all, "not read yet: restart first");
        f.write_all_at(&[0; 512], (PS5_START + 1) * 512).unwrap();
        refused(all, "gone but for the copy at its end");
        let old = Layout::new(512, PS5_START, all - 1 - PS5_TAIL, 32, &g(0));
        gpt::write(&f, &old, &[]).unwrap();
        refused(all, "`ps5-install plain` changes it");
        f.write_all_at(&[0; 512], (PS5_START + 1) * 512).unwrap();
        refused(all, "`ps5-install plain` changes it");

        f.set_len(0).unwrap();
        f.set_len(SECTORS * 512).unwrap();
        let (start, end, _) = layout(SECTORS);
        let named = |name: &str| [entry(1, gpt::ROOT_X86_64, g(1), start, end, name)];
        let write = |parts: &[Entry]| write_table(&f, 0, SECTORS, parts, &g(0)).unwrap();
        write(&[]);
        assert_eq!(root_in(&f, SECTORS), Ok(false), "an empty table");
        write(&parts(SECTORS, false).unwrap());
        assert_eq!(root_in(&f, SECTORS), Ok(false), "init_empty's");
        write(&named("other"));
        refused(SECTORS, "not the ones ps5-install init makes");
        // The kernel shows an SSD with such a table whole: PS5 OS's areas are not left out.
        let whole = gpt::m2_root(&f, SECTORS, false, signature_at).unwrap_err();
        assert!(whole.contains("not the ones ps5-install init makes"), "{whole}");
        write(&named(M2_ROOT));
        assert_eq!(root_in(&f, SECTORS), Ok(true));
        // The primary gone: the backup says it still.
        f.write_all_at(&[0; 512], 512).unwrap();
        assert_eq!(root_in(&f, SECTORS), Ok(true));
        // The backup's entries changed under its CRC32: no table says there is a root, and none that there is not.
        f.write_all_at(b"X", (SECTORS - 33) * 512 + 56).unwrap();
        refused(SECTORS, "does not pass its checks");
        let _ = fs::remove_file(&img);
    }

    /// An SSD shown whole is erased only when nothing on it is known: PS5 OS's areas have no table and no signature.
    #[test]
    fn an_ssd_shown_whole_is_erased_only_without_a_system() {
        let (img, f) = image("shown-whole");
        let all = SIZE / 512;
        let empty = || {
            f.set_len(0).unwrap();
            f.set_len(SIZE).unwrap();
        };
        let ask = || gpt::m2_root(&f, all, false, signature_at);
        let refused = |why: &str| {
            let e = ask().unwrap_err();
            assert!(e.contains(why) && e.contains("not erasing it"), "{e}");
        };
        let theirs = || {
            empty();
            write_table(&f, 0, all, &[entry(1, gpt::ROOT_X86_64, g(1), 2048, 1 << 20, "other")], &g(0)).unwrap();
        };
        assert_eq!(ask(), Ok(false), "an empty SSD");
        for at in [0, PS5_START * 512] {
            for (off, magic, name) in [(0, &b"LUKS\xba\xbe"[..], "crypto_LUKS"), (0x10040, b"_BHRfS_M", "btrfs")] {
                empty();
                f.write_all_at(magic, at + off).unwrap();
                refused(&format!("it has a {name} signature"));
            }
        }
        empty();
        write_table(&f, PS5_START, SECTORS, &parts(SECTORS, true).unwrap(), &g(0)).unwrap();
        refused("not read yet: restart first");
        theirs();
        refused("not the ones ps5-install init makes");
        // The header at LBA 1 damaged, with nothing behind it.
        f.write_all_at(&[0; 512], (all - 1) * 512).unwrap();
        f.write_all_at(b"X", 512 + 60).unwrap();
        refused("does not pass its checks");
        // The backup behind the protective MBR, whole and damaged.
        theirs();
        f.write_all_at(&[0; 512], 512).unwrap();
        refused("not the ones ps5-install init makes");
        f.write_all_at(b"X", (all - 1) * 512 + 60).unwrap();
        refused("does not pass its checks");
        // PS5 OS's format over the start: no system starts from the backup alone.
        theirs();
        f.write_all_at(&vec![0; 1 << 20], 0).unwrap();
        assert_eq!(ask(), Ok(false), "a backup alone");
        f.write_all_at(b"LUKS\xba\xbe", PS5_START * 512).unwrap();
        refused("it has a crypto_LUKS signature");
        let _ = fs::remove_file(&img);
    }
}
