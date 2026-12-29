//! The kernel configurations of an image in a store, before it is installed.
use crate::Res;
use psboot_images::oci;
use psboot_mklive::read_layers;
use psboot_squashfs::layer;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::Ordering;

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
        if psboot_registry::CANCEL.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        Ok(())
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

#[cfg(test)]
pub(crate) mod tests {
    use psboot_images::oci;
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    fn sh(dir: &Path, script: &str) {
        let r = Command::new("sh").arg("-ec").arg(script).current_dir(dir).output().unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    }

    /// A layout of two layers, gzip then zstd, as a store holds one, in dir/layout; with `config` as its kernel's
    /// configuration, if any: its manifest's digest.
    pub(crate) fn layout(dir: &Path, config: Option<&str>) -> String {
        layout_of(dir, config, false)
    }

    /// [`layout`]; `linked`, the configuration is a hard link to an object, as in a layer made from an ostree commit.
    pub(crate) fn layout_of(dir: &Path, config: Option<&str>, linked: bool) -> String {
        let m = "usr/lib/modules/6.9.1";
        let config = config.map_or(String::new(), |c| format!("echo {c} > 1/{m}/config"));
        let _ = fs::create_dir_all(dir.join("1").join(m));
        sh(dir, &config);
        let members = if linked { "sysroot usr etc bin" } else { "." };
        if linked {
            sh(dir, &format!("o=1/sysroot/ostree/repo/objects/ab; mkdir -p $o; ln 1/{m}/config $o/cd.file"));
        }
        sh(
            dir,
            &(format!("MEMBERS='{members}'; ")
                + "m=usr/lib/modules/6.9.1; mkdir -p 1/$m/kernel/fs/squashfs 1/$m/kernel/lib/lz4 \
                1/$m/kernel/drivers/gpu 1/etc 1/bin 2/etc 2/usr/lib/bootc/kargs.d
            echo kernel > 1/$m/vmlinuz; echo sq > 1/$m/kernel/fs/squashfs/squashfs.ko.xz
            echo lz > 1/$m/kernel/lib/lz4/lz4_decompress.ko.xz; echo gpu > 1/$m/kernel/drivers/gpu/gpu.ko.xz
            printf '%s\\n' 'kernel/fs/squashfs/squashfs.ko.xz: kernel/lib/lz4/lz4_decompress.ko.xz' \
                'kernel/lib/lz4/lz4_decompress.ko.xz:' 'kernel/drivers/gpu/gpu.ko.xz:' > 1/$m/modules.dep
            echo old > 1/etc/gone; echo sh > 1/bin/sh; touch 2/etc/.wh.gone; echo new > 2/etc/new
            echo 'kargs = [\"psboot-test=live\", \"quiet\"]' > 2/usr/lib/bootc/kargs.d/10-test.toml
            tar --owner=0 --group=0 -C 1 -cf - $MEMBERS | gzip -n > l1
            tar --owner=0 --group=0 -C 2 -cf - . | zstd -q > l2"),
        );
        let blob = |name: &str| fs::read(dir.join(name)).unwrap();
        let (l1, l2, config) = (blob("l1"), blob("l2"), br#"{"architecture":"amd64","os":"linux"}"#.to_vec());
        let d = |b: &[u8]| oci::digest(b);
        let manifest = format!(
            r#"{{"schemaVersion":2,"mediaType":"{}","config":{{"mediaType":"{}","digest":"{}","size":{}}},"layers":[{{"mediaType":"application/vnd.oci.image.layer.v1.tar+gzip","digest":"{}","size":{}}},{{"mediaType":"application/vnd.oci.image.layer.v1.tar+zstd","digest":"{}","size":{}}}]}}"#,
            oci::MANIFEST,
            oci::CONFIG,
            d(&config),
            config.len(),
            d(&l1),
            l1.len(),
            d(&l2),
            l2.len()
        );
        let digest = d(manifest.as_bytes());
        let plan = psboot_images::store::Plan::new(manifest.as_bytes(), &digest).unwrap();
        let l = dir.join("layout");
        fs::create_dir_all(l.join("blobs/sha256")).unwrap();
        for b in [&config, &l1, &l2, &manifest.into_bytes()] {
            fs::write(l.join(oci::blob_path(&d(b)).unwrap()), b).unwrap();
        }
        fs::write(l.join("oci-layout"), psboot_images::store::LAYOUT_VERSION).unwrap();
        fs::write(l.join("index.json"), &plan.index_json).unwrap();
        digest
    }
}
