//! The artifacts this build's installers take, by digest: what the build's environment names, else the files beside
//! this one, one line each, which .github/workflows/install-bump.yml keeps at the newest builds of install/runtime and
//! install/partitioner.

/// The installer runtime (docs/installer.md, Method).
pub fn runtime() -> &'static str {
    pin(option_env!("PSBOOT_INSTALL_RUNTIME"), include_str!("runtime.pin"))
}

/// The partitioning tool.
pub fn partitioner() -> &'static str {
    pin(option_env!("PSBOOT_INSTALL_PARTITIONER"), include_str!("partitioner.pin"))
}

fn pin(named: Option<&'static str>, file: &'static str) -> &'static str {
    named.filter(|n| !n.is_empty()).unwrap_or(file).trim()
}

#[cfg(test)]
mod tests {
    #[test]
    fn by_digest() {
        for p in [super::runtime(), super::partitioner()] {
            let digest = psboot_images::registry::Reference::parse(p).unwrap().digest.unwrap();
            assert!(psboot_images::oci::sha256(&digest).is_ok(), "{p}");
        }
    }
}
