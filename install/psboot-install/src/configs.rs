//! The kernel configurations of an image in a store, before it is installed.
use crate::Res;
use psboot_images::oci;
use psboot_mklive::read_layers;
use psboot_squashfs::layer;
use std::collections::BTreeMap;
use std::path::Path;

/// The most of an image's kernel configurations read: each is a few hundred KiB.
const CONFIGS_MAX: u64 = 16 << 20;

/// The kernel configurations (`usr/lib/modules/<release>/config`, `boot/config-<release>`) of an image, read from its
/// layers.
#[derive(Default)]
struct Configs {
    files: BTreeMap<String, Vec<u8>>,
    size: u64,
}

impl layer::Keep for Configs {
    fn wants(&mut self, p: &str) -> bool {
        let modules = || p.strip_prefix("usr/lib/modules/").and_then(|r| r.strip_suffix("/config"));
        let release = p.strip_prefix("boot/config-").or_else(modules);
        // An upper layer's copy is the image's.
        release.is_some_and(|r| !r.is_empty() && !r.contains('/')) && !self.files.contains_key(p)
    }

    fn fits(&mut self, size: u64) -> Result<(), String> {
        self.size = self.size.saturating_add(size);
        if self.size > CONFIGS_MAX {
            return Err(format!("more than {} MiB of kernel configurations", CONFIGS_MAX >> 20));
        }
        Ok(())
    }

    fn got(&mut self, p: &str, data: Vec<u8>) {
        self.files.insert(p.into(), data);
    }

    fn room(&mut self) -> Result<(), String> {
        crate::auto::downloads_cancelled()
    }
}

/// The kernel configurations in the layers of `image`, the layout `dir`'s, its blobs checked already: read top
/// layer first, nothing written. By them an image's need of a kernel bundle (crate::kernel)
/// is known before it is installed.
pub(crate) fn kernel_configs(dir: &Path, image: &oci::Image) -> Res<Vec<String>> {
    let mut configs = Configs::default();
    read_layers(dir, image, &mut configs)?;
    Ok(configs.files.into_values().map(|c| String::from_utf8_lossy(&c).into_owned()).collect())
}
