//! /proc/self/mountinfo.
use psboot_blk::mounts::{Mount, mounts};
use std::fs;
use std::path::{Path, PathBuf};

const MOUNTS: &str = "/proc/self/mountinfo";

fn read() -> Result<String, String> {
    fs::read_to_string(MOUNTS).map_err(|e| format!("{MOUNTS}: {e}"))
}

/// Every mount point, in mount order.
pub fn mount_points() -> Vec<PathBuf> {
    mount_points_read().unwrap_or_default()
}

/// [`mount_points`], refused when the table cannot be read.
pub(crate) fn mount_points_read() -> Result<Vec<PathBuf>, String> {
    Ok(mounts(&read()?).map(|m| m.at.into()).collect())
}

/// Mounted file systems: (device, mount point, type).
pub(crate) fn table() -> Result<Vec<(String, PathBuf, String)>, String> {
    Ok(mounts(&read()?).map(|m| (m.dev, m.at.into(), m.kind.into())).collect())
}

/// The mounts in `text` whose source is the block device `dev`, a bind mount of it too.
fn mounts_of<'a>(text: &'a str, dev: &str) -> impl Iterator<Item = Mount<'a>> {
    let canon = |p: &str| fs::canonicalize(p).unwrap_or(p.into());
    let want = canon(dev);
    mounts(text).filter(move |m| Path::new(&m.dev).is_absolute() && canon(&m.dev) == want)
}

/// Where the block device `dev` is mounted (a bind mount of it too), in mount order.
pub fn of(dev: &str) -> Result<Vec<PathBuf>, String> {
    Ok(mounts_of(&read()?, dev).map(|m| m.at.into()).collect())
}

/// Where `dev` is mounted writable, first.
pub(crate) fn writable(dev: &str) -> Result<Option<PathBuf>, String> {
    Ok(writable_in(&read()?, dev))
}

fn writable_in(text: &str, dev: &str) -> Option<PathBuf> {
    let rw = |o: &str| o.split(',').any(|o| o == "rw");
    mounts_of(text, dev).find(|m| rw(m.own) && rw(m.options)).map(|m| m.at.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mounted_writable() {
        let m = "\
1 0 8:1 / /a ro,relatime - ext4 /dev/nosuch1 rw
2 0 8:2 / /b rw - ext4 /dev/nosuch2 rw
3 0 8:1 / /c\\040d rw,noatime shared:1 - ext4 /dev/nosuch1 rw
4 0 8:3 / /e rw - ext4 /dev/nosuch3 ro
";
        assert_eq!(writable_in(m, "/dev/nosuch1"), Some(PathBuf::from("/c d")));
        assert_eq!(writable_in(m, "/dev/nosuch3"), None);
        assert_eq!(writable_in(m, "/dev/nosuch4"), None);
    }
}
