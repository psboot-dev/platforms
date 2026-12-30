//! psboot-bios: psboot on a BIOS PC, whose disk's MBR starts it; `USAGE` says how. psboot.efi there is this tool's to
//! write (psboot/kept-by, psboot's docs/contracts.md): the boot code knows its blocks. The rest is psbootctl's.
mod boot;
mod place;

use psboot_core::{config, uki, version};
use psboot_formats::pe;
use psboot_formats::uki::{LINUX, program};
use std::collections::HashSet;
use std::fs;
use std::io::Cursor;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

type Result<T = ()> = std::result::Result<T, String>;

const OWN: &str = "EFI/psboot/psboot.efi";
/// The one before, beside it.
const BEFORE: &str = "psboot.efi.old";
const KEPT_BY: &str = "psboot/kept-by";
const SYSTEM_EFI: &str = "/usr/lib/psboot/psboot.efi";
/// uefi/build.sh's, with pc/shim.
const SHIM: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/uboot-shim"));

const USAGE: &str = "usage: psboot-bios [status]              the disks whose MBR starts psboot, and how
       psboot-bios install [<psboot.efi>] <disk>
                                       psboot as EFI/psboot/psboot.efi on the ESP, else in /boot, of <disk>, whose MBR
                                       then starts it (over another boot loader's file: --force)
       psboot-bios update [<psboot.efi>]
                                       that psboot.efi when <psboot.efi> is newer, the one before as psboot.efi.old,
                                       and the MBR's boot code, where the file's blocks or psboot-bios changed;
                                       --graceful: no error without a psboot an MBR starts
       psboot-bios remove              psboot.efi and the boot code, for the one before it; psboot/ stays (--force:
                                       also without the one before)
       psboot-bios image <image> [<kernel arguments>]
                                       boot code in a disk image, for the psboot.efi in EFI/BOOT on its ESP
  --esp <dir>   the ESP, or a directory on ext4, xfs or btrfs, else $SYSTEMD_ESP_PATH, else /efi, /boot/efi or /boot
<psboot.efi> left out: /usr/lib/psboot/psboot.efi, a package's or an image's. Its Linux, linux-x86_64.efi, is read from
beside it or from the release's unpacked zip it is in: both are one file on the disk.";

#[derive(Default)]
struct Opts {
    esp: Option<PathBuf>,
    force: bool,
    graceful: bool,
}

fn main() -> ExitCode {
    let (mut o, mut args) = (Opts::default(), vec![]);
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--esp" => match it.next().filter(|v| !v.is_empty()) {
                Some(v) => o.esp = Some(v.into()),
                None => args.push(a),
            },
            "--force" => o.force = true,
            "--graceful" => o.graceful = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ => args.push(a),
        }
    }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let r = match a[..] {
        [] | ["status"] => status(&o),
        ["install", ref w @ ..] => {
            let (disk, file): (Vec<&str>, Vec<&str>) = w.iter().partition(|p| psboot_blk::root::is_block(Path::new(p)));
            match (&file[..], &disk[..]) {
                ([] | [_], [] | [_]) => install(&o, file.first().copied(), disk.first().copied()),
                _ => Err(USAGE.into()),
            }
        }
        ["update"] => update(&o, None, SHIM).map(drop),
        // Without a file the rest is psboot-update.service's.
        ["update", f] => update(&o, Some(f), SHIM).map(|dir| dir.iter().for_each(|d| the_rest(Some(f), d))),
        ["remove"] => remove(&o),
        ["image", image] => in_image(image, ""),
        ["image", image, line] => in_image(image, line),
        _ => Err(USAGE.into()),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("psboot-bios: {e}");
            ExitCode::FAILURE
        }
    }
}

fn read(p: &Path) -> Result<Vec<u8>> {
    fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// `data` at `p`, all or nothing.
fn put(p: &Path, data: &[u8]) -> Result {
    let at = |e: std::io::Error| format!("{}: {e}", p.display());
    fs::create_dir_all(p.parent().unwrap()).map_err(at)?;
    config::replace(p, data).map_err(at)
}

/// The directory the user named.
fn named(o: &Opts) -> Option<PathBuf> {
    o.esp.clone().or_else(|| std::env::var_os("SYSTEMD_ESP_PATH").map(PathBuf::from))
}

/// Where psboot may be: [`named`]'s alone, else on the ESP and in /boot, on any file system.
fn places(o: &Opts) -> Vec<PathBuf> {
    if let Some(e) = named(o) {
        return vec![e];
    }
    let fat = |d: &Path| {
        let Ok(c) = std::ffi::CString::new(d.as_os_str().as_bytes()) else { return false };
        let mut s: libc::statfs = unsafe { std::mem::zeroed() };
        unsafe { libc::statfs(c.as_ptr(), &mut s) == 0 && s.f_type as i64 == libc::MSDOS_SUPER_MAGIC as i64 }
    };
    let esps = ["/efi", "/boot/efi"].map(PathBuf::from).into_iter().filter(|d| d.join("EFI").is_dir() && fat(d));
    esps.chain([PathBuf::from("/boot")]).collect()
}

fn is_psboot(b: &[u8]) -> bool {
    let info = b"#### LoaderInfo: psboot-stub ";
    b.windows(info.len()).any(|w| w == info)
}

/// psboot's Linux that comes with the psboot.efi `src`: beside it, else in the release's zip that `src` is in.
fn linux_of(src: &Path) -> PathBuf {
    let beside = src.with_file_name(LINUX.rsplit('/').next().unwrap());
    let src = fs::canonicalize(src).unwrap_or(src.into());
    let zip = src.ancestors().nth(3).filter(|_| src.ends_with("EFI/BOOT/BOOTX64.EFI")).map(|t| t.join(LINUX));
    zip.filter(|z| !beside.is_file() && z.is_file()).unwrap_or(beside)
}

/// The psboot.efi `given`, else the system's: its path and bytes, with its Linux from the file beside it: the MBR's code
/// reads one file.
fn source(given: Option<&str>) -> Result<(PathBuf, Vec<u8>)> {
    let p = PathBuf::from(given.unwrap_or(SYSTEM_EFI));
    if given.is_none() && !p.exists() {
        return Err("which psboot.efi? EFI/BOOT/BOOTX64.EFI of psboot-x86_64.zip".into());
    }
    let mut b = read(&p)?;
    if is_psboot(&b) && matches!(program(&mut Cursor::new(&b)), Ok(true)) {
        let linux = linux_of(&p);
        b = pe::join(&b, &read(&linux)?).map_err(|e| format!("{} with {}: {e}", p.display(), linux.display()))?;
    }
    if !is_psboot(&b) || uki::info_at(&mut Cursor::new(&b), 0).is_err() {
        return Err(format!("{}: not psboot", p.display()));
    }
    match version::word(&mut Cursor::new(&b), version::MACHINE) {
        Some(m) => Err(format!("{}: psboot for {m}, not for a PC", p.display())),
        None => Ok((p, b)),
    }
}

fn version_of(b: &[u8]) -> String {
    version::word(&mut Cursor::new(b), version::VERSION).unwrap_or_default()
}

fn install(o: &Opts, given: Option<&str>, disk: Option<&str>) -> Result {
    let (src, data) = source(given)?;
    if SHIM.is_empty() {
        return Err("built without a uboot-shim (UBOOT_SHIM=)".into());
    }
    let p = place::target(o, disk)?;
    p.check(SHIM)?;
    p.mend();
    let (dir, own) = (p.dir.clone(), p.dir.join(OWN));
    if !o.force && fs::read(&own).is_ok_and(|b| !is_psboot(&b)) {
        return Err(format!("{} is another boot loader: --force to put psboot over it", own.display()));
    }
    let next = p.next(&data, SHIM)?;
    put(&dir.join(KEPT_BY), b"psboot-bios\n")?;
    next.put()?;
    println!("{}: psboot from {}", own.display(), src.display());
    the_rest(given, &dir);
    Ok(())
}

/// The plugins on the ESP, the menu's logo and psbootctl itself, by the psbootctl in the psboot.efi `given`, else the
/// system's.
fn the_rest(given: Option<&str>, dir: &Path) {
    let mut c = match given {
        Some(f) => {
            let mut c = Command::new("sh");
            // sh looks for a bare name in PATH too.
            c.arg(fs::canonicalize(f).unwrap_or(f.into()));
            c
        }
        None => Command::new("psbootctl"),
    };
    match c.args(["--graceful", "update", "--esp"]).arg(dir).args(given).status() {
        Ok(s) if s.success() => {}
        Ok(s) => println!("warning: psbootctl update: {s}"),
        Err(e) => println!("warning: psbootctl update: {e}"),
    }
}

/// What the file system of `p` has free, and its block's size, in bytes.
fn space(p: &Path) -> Result<(u64, u64)> {
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return Err(format!("{}: {}", p.display(), std::io::Error::last_os_error()));
    }
    let block = (s.f_frsize as u64).max(1);
    Ok((s.f_bavail as u64 * block, block))
}

/// The psboot an MBR starts made the one of `given` when that is newer, with `shim`. Its directory; none with --graceful
/// where no MBR starts one.
fn update(o: &Opts, given: Option<&str>, shim: &[u8]) -> Result<Option<PathBuf>> {
    let Some(p) = places(o).iter().find_map(|d| place::started(d)) else {
        let why = "no disk's MBR starts psboot";
        if !o.graceful {
            return Err(format!("{why}: psboot-bios install"));
        }
        println!("{why}: nothing updated");
        return Ok(None);
    };
    p.mend();
    let (dir, own) = (p.dir.clone(), p.dir.join(OWN));
    let source = if given.is_none() && !Path::new(SYSTEM_EFI).exists() { None } else { Some(source(given)?) };
    let have = read(&own).unwrap_or_default();
    let (had, new) = (version_of(&have), source.as_ref().map(|s| version_of(&s.1)).unwrap_or_default());
    match source {
        Some((src, data)) if data != have && version::newer(&new, &had) => {
            let (free, block) = space(&dir)?;
            // Beside the one there, with a block for its name.
            let need = data.len().next_multiple_of(block as usize) as u64 + block;
            if need > free && free + p.drop_old(need - free) < need {
                let kib = |b: u64| b.div_ceil(1024);
                let (need, free) = (kib(need), kib(free));
                return Err(format!("{}: {need} KiB needed, {free} KiB free: nothing written", dir.display()));
            }
            place::next(p, &data, shim)?.put()?;
            println!("{}: psboot {new} from {} (was {had})", own.display(), src.display());
        }
        source => {
            if let Some((_, data)) = source {
                let why =
                    if data == have { "the same".into() } else { format!("{had} there, not older than {new}: left") };
                println!("{}: {why}", own.display());
            }
            place::refresh(&dir, shim)?;
        }
    }
    Ok(Some(dir))
}

fn remove(o: &Opts) -> Result {
    let all = places(o);
    let kept = |d: &&PathBuf| place::started(d).is_some() || d.join(KEPT_BY).is_file();
    let dir = all.iter().find(kept).ok_or("no disk's MBR starts psboot")?;
    place::undo(dir, o.force)?;
    let own = dir.join(OWN);
    match fs::remove_file(&own) {
        Ok(()) => println!("{}: removed", own.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", own.display())),
    }
    for f in [own.with_file_name(BEFORE), own.with_file_name("psboot.efi.new"), dir.join(KEPT_BY)] {
        let _ = fs::remove_file(f);
    }
    let _ = fs::remove_dir(own.parent().unwrap());
    let _ = fs::remove_dir_all(dir.join("psboot/cache"));
    Ok(())
}

/// Of [`place::status`]'s, one line a disk: its own psboot's first, which another place on the disk calls another.
fn by_disk(mut all: Vec<(bool, PathBuf, String)>) -> Vec<String> {
    let mut disks = HashSet::new();
    all.sort_by_key(|(own, ..)| !own);
    all.into_iter().filter(|(_, disk, _)| disks.insert(disk.clone())).map(|(.., line)| line).collect()
}

fn status(o: &Opts) -> Result {
    if unsafe { libc::geteuid() } != 0 {
        return Err("run as root: it reads the disks' first sectors".into());
    }
    let (mut all, mut why) = (vec![], vec![]);
    for d in places(o) {
        match place::status(&d, named(o).is_some()) {
            Ok(l) => all.extend(l),
            Err(e) => why.push(e),
        }
    }
    if all.is_empty() {
        if !why.is_empty() {
            return Err(why.join(", "));
        }
        println!("no disk's MBR starts psboot");
    }
    by_disk(all).iter().for_each(|l| println!("{l}"));
    Ok(())
}

/// The shim in the BIOS boot partition of a disk image, or after its MBR, which starts it; U-Boot starts the ESP's
/// EFI/BOOT/BOOTX64.EFI, with the kernel arguments `line`.
fn in_image(image: &str, line: &str) -> Result {
    let at = |e: std::io::Error| format!("{image}: {e}");
    let d = fs::OpenOptions::new().read(true).write(true).open(image).map_err(at)?;
    if !d.metadata().map_err(at)?.is_file() {
        return Err(format!("{image}: no image: psboot-bios install, for a disk"));
    }
    let lba = boot::code(SHIM, line, None).and_then(|c| boot::write(&d, boot::SECTOR, &c)).map_err(at)?;
    boot::activate(&d).map_err(at)?;
    println!("{image}: the shim at LBA {lba}, the MBR starts it");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A psboot.efi of `parts`.
    pub fn efi(parts: &[(&str, &str)]) -> Vec<u8> {
        front(&[parts, &[(".linux", "K")]].concat())
    }

    /// One of `parts` alone.
    fn front(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut stub = vec![0u8; 0x400];
        for (at, b) in [
            (0, &b"MZ"[..]),
            (0x3c, &[0x40]),
            (0x40, b"PE\0\0"),
            (0x54, &[0xf0]),
            (0x58, &[0x0b, 2]),
            (0x58 + 32, &[0, 0x10]),
            (0x58 + 36, &[0, 2]),
            (0x58 + 60, &[0, 4]),
            (0x3c0, b"#### LoaderInfo: psboot-stub 0.1.0 ####"),
        ] {
            stub[at..at + b.len()].copy_from_slice(b);
        }
        let parts: Vec<_> = parts.iter().map(|(n, b)| (*n, b.as_bytes())).collect();
        pe::build(&stub, &parts).unwrap()
    }

    #[test]
    fn one_line_a_disk() {
        let of = |own, disk: &str, line: &str| (own, PathBuf::from(disk), String::from(line));
        let all =
            vec![of(false, "sda", "another"), of(true, "sda", "own"), of(false, "sdb", "b"), of(false, "sdb", "b")];
        assert_eq!(by_disk(all), ["own", "b"]);
    }

    #[test]
    fn only_a_pcs_psboot() {
        let p = std::env::temp_dir().join(format!("psboot-bios-efi-{}", std::process::id()));
        let of = |b: &[u8]| {
            fs::write(&p, b).unwrap();
            source(p.to_str()).map(|s| version_of(&s.1))
        };
        assert_eq!(of(&efi(&[(version::VERSION, "0.2.0")])).unwrap(), "0.2.0");
        assert!(of(&efi(&[(version::MACHINE, "ps5")])).unwrap_err().ends_with("psboot for ps5, not for a PC"));
        assert!(of(b"MZ").unwrap_err().ends_with("not psboot"));
        fs::remove_file(&p).unwrap();
    }

    #[test]
    fn psboot_efi_and_its_linux_are_one_file() {
        let d = std::env::temp_dir().join(format!("psboot-bios-linux-{}", std::process::id()));
        let (zip, lib) = (d.join("EFI/BOOT/BOOTX64.EFI"), d.join("lib/psboot.efi"));
        let linux = pe::build(&pe::hollow("x86_64").unwrap(), &[(".osrel", b"ID=psboot\n"), (".linux", b"K")]).unwrap();
        for (at, beside) in [(&zip, d.join(LINUX)), (&lib, d.join("lib/linux-x86_64.efi"))] {
            put(at, &front(&[(version::VERSION, "0.2.0")])).unwrap();
            assert!(source(at.to_str()).unwrap_err().contains("linux-x86_64.efi: "));
            put(&beside, &linux).unwrap();
            assert!(source(at.to_str()).unwrap().1 == efi(&[(version::VERSION, "0.2.0")]));
        }
        fs::remove_dir_all(&d).unwrap();
    }
}
