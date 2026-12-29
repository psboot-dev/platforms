//! GPT (psboot's), and PS5 OS's areas of the M.2 SSD, which the kernel leaves out once a GPT is between them
//! (kernel/patches/ps5-m2-plain.patch).
use crate::root::{M2_ESP, M2_ROOT, is_m2};
pub use psboot_blk::gpt::*;
use std::fs::{self, File};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;
use std::path::Path;

/// What PS5 OS keeps of its M.2 SSD, in 512-byte sectors at the start and at the end.
pub const PS5_START: u64 = 65536;
pub const PS5_TAIL: u64 = 34224;

/// The number of the M.2 SSD's ESP, as ps5-install makes it, in the table `t`.
pub fn m2_esp(t: &[Entry]) -> Option<u32> {
    t.iter().find(|e| e.kind == ESP && e.name == M2_ESP).map(|e| e.n)
}

/// Whether the kernel shows the NVMe disk `name` without PS5 OS's areas; not so for one that cannot tell.
pub fn shown_plain(name: &str) -> bool {
    fs::read_to_string(format!("/sys/class/block/{name}/ps5_plain")).is_ok_and(|s| s.trim() == "1")
}

/// Whether the open M.2 SSD is shown without PS5 OS's areas; one that is no NVMe disk (a test's) when it has a GPT.
pub fn plain(f: &File) -> bool {
    let dev = fs::read_link(format!("/proc/self/fd/{}", f.as_raw_fd())).unwrap_or_default();
    match dev.strip_prefix("/dev").ok().and_then(Path::to_str).filter(|n| is_m2(n)) {
        Some(n) => shown_plain(n),
        None => table_at(f, 1, 512).is_some(),
    }
}

/// What the GPT is that an SSD of `sectors`, shown whole, has between PS5 OS's areas, where nothing reads it now. None
/// without one.
pub fn unread(f: &File, sectors: u64) -> Option<&'static str> {
    // Whether the header at `lba` says it is there on the whole SSD.
    let old = |lba: u64| {
        let mut h = [0; 512];
        f.read_exact_at(&mut h, lba * 512).ok().filter(|()| h.starts_with(SIGNATURE))?;
        Some(le(&h, 24, 8) == lba)
    };
    // The kernel asks the first header alone.
    match (old(PS5_START + 1), sectors.checked_sub(1 + PS5_TAIL).and_then(old)) {
        (Some(true), _) | (None, Some(true)) => {
            Some("its partition table is of psboot 0.2.0-pre.2 or older, whose `ps5-install plain` changes it")
        }
        (Some(false), _) => Some("its partition table is not read yet: restart first"),
        (None, Some(false)) => Some(
            "its partition table is gone but for the copy at its end, which no start reads; only \
             `ps5-install init` (in psboot's shell, or with sudo in a running Linux) makes a new one, erasing the SSD",
        ),
        (None, None) => None,
    }
}

/// Whether `mbr` is a GPT's protective one.
fn protective(mbr: &[u8; 512]) -> bool {
    mbr[510..] == [0x55, 0xaa] && (0..4).any(|i| mbr[450 + 16 * i] == 0xee)
}

/// Whether a GPT on the M.2 SSD of `sectors`, shown `plain` or whole, has the root `ps5-install init` makes as its
/// partition 1; `Ok(false)`: the SSD may be erased without asking whether Linux is on it. Read from the disk, not from
/// the kernel's partitions, which may not be there yet, with its backup. An error when that cannot be told: the disk is
/// not read, a table on it fails its checks, one is where the kernel does not read it ([`unread`]), it holds partitions
/// init did not make, or `signature` (psboot_install's `signature_at`) knows what is at its start or after PS5 OS's
/// first sectors, where an SSD shown plain starts.
pub fn m2_root(
    f: &File,
    sectors: u64,
    plain: bool,
    signature: fn(&File, u64) -> io::Result<Option<&'static str>>,
) -> Result<bool, String> {
    let refused = |why: &str| {
        Err(format!(
            "{why}, so Linux may be on it; not erasing it. To erase it all the same: ps5-install init, in psboot's \
             shell, or with sudo in a running Linux"
        ))
    };
    if !plain && let Some(why) = unread(f, sectors) {
        return refused(why);
    }
    let read = |lba: u64| {
        let mut b = [0; 512];
        f.read_exact_at(&mut b, lba * 512).map(|()| b).map_err(|e| format!("read: {e}"))
    };
    // On an SSD shown whole a backup counts only as Linux counts it: PS5 OS's format may leave a PC's there.
    let backup = plain || protective(&read(0)?);
    let (mut found, mut failed, mut others) = (false, false, false);
    for lba in [Some(1), backup.then_some(sectors - 1)].into_iter().flatten() {
        if !read(lba)?.starts_with(SIGNATURE) {
            continue;
        }
        match read_at(f, lba, 512) {
            Some(t) if t.iter().any(|e| e.n == 1 && e.name == M2_ROOT) => return Ok(true),
            // Without the root, init's has only the ESP.
            Some(t) => (found, others) = (true, others || t.iter().any(|e| Some(e.n) != m2_esp(&t))),
            None => failed = true,
        }
    }
    if failed {
        return refused("a partition table on it does not pass its checks");
    }
    if others {
        return refused("its partitions are not the ones ps5-install init makes");
    }
    if !(plain && found) {
        for at in [0, PS5_START * 512] {
            if let Some(kind) = signature(f, at).map_err(|e| format!("read: {e}"))? {
                return refused(&format!("it has a {kind} signature"));
            }
        }
    }
    Ok(false)
}
