//! An initramfs of busybox and a script, whose system may run systemd (namiOS'; docs/bundle.md).
use super::Files;
use psboot_formats::cpio::{HEADER, header};
use std::fs;
use std::io::{self, Read};
use std::path::Path;

/// Beside [`super::INIT`].
pub const FILES: &Files = &[
    ("init", include_str!("busybox/init.sh")),
    ("switch_root.sh", include_str!("busybox/switch_root.sh")),
    ("start.sh", include_str!("busybox/start.sh")),
];

/// The longest name the kernel unpacks: PATH_MAX.
const NAME_MAX: u32 = 4096;

/// Whether the /init of the initrd `from` is a script of busybox' own shell; not when it is after an archive compressed
/// by other than zstd.
pub fn is_init(from: &Path) -> io::Result<bool> {
    script_of(&mut io::BufReader::new(fs::File::open(from)?), b"#!/bin/busybox sh\n", false)
}

/// Whether the first /init in the archives `r` begins with `line`; one in zstd is the last looked at.
fn script_of(r: &mut dyn io::BufRead, line: &[u8], unpacked: bool) -> io::Result<bool> {
    while let Some(&first) = r.fill_buf()?.first() {
        // Zeros between archives.
        if first == 0 {
            r.consume(1);
            continue;
        }
        if first == 0x28 && !unpacked {
            let zstd = ruzstd::decoding::StreamingDecoder::new(r).map_err(io::Error::other)?;
            return script_of(&mut io::BufReader::new(zstd), line, true);
        }
        let mut h = [0u8; HEADER];
        r.read_exact(&mut h)?;
        let h = header(&h)?;
        if h.namesize > NAME_MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "cpio: a name too long"));
        }
        let mut name = vec![0; (HEADER + h.namesize as usize).next_multiple_of(4) - HEADER];
        r.read_exact(&mut name)?;
        let mut data = r.take(u64::from(h.size).next_multiple_of(4));
        if [&b"init\0"[..], b"./init\0", b"/init\0"].contains(&&name[..h.namesize as usize]) {
            let mut start = vec![];
            data.take(line.len() as u64).read_to_end(&mut start)?;
            return Ok(start == line);
        }
        io::copy(&mut data, &mut io::sink())?;
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use psboot_formats::cpio::{Entry, FILE, write};

    /// The system's init script is run by its own bash, and one that begins with redirections goes on.
    #[test]
    fn the_systems_init_script() {
        use std::process::Command;
        let t = std::env::temp_dir().join(format!("bundle-boot-switch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let at = t.display();
        for d in ["lib", "run/psboot-kernel", "root/dev"] {
            fs::create_dir_all(t.join(d)).unwrap();
        }
        let file = |name: &str| FILES.iter().find(|(n, _)| *n == name).unwrap().1;
        fs::write(t.join("lib/start.sh"), file("start.sh")).unwrap();
        fs::write(t.join("lib/stopped"), "").unwrap();
        let switch = file("switch_root.sh").replace("/usr/lib/psboot-kernel", &format!("{at}/lib"));
        let switch = switch.replace(" /run/psboot-kernel/\n", &format!(" {at}/run/psboot-kernel/\n"));
        let switch = format!("mount() {{ :; }}\n{}", switch.replace("exec busybox", "exec echo"));
        for line in ["#!/nix/store/a-bash/bin/bash", "#! /nix/store/a-bash/bin/bash"] {
            let _ = fs::remove_dir(t.join("root/dev/psboot-run"));
            fs::write(t.join("root/init"), format!("{line}\nexec 3> /dev/null\necho up\n")).unwrap();
            let o = Command::new("sh").args(["-c", &switch, "sh"]).arg(t.join("root")).arg("/init").output().unwrap();
            let said = String::from_utf8(o.stdout).unwrap();
            let want = "/nix/store/a-bash/bin/bash /dev/psboot-run/psboot-kernel/start.sh /init";
            assert_eq!(said, format!("switch_root {at}/root {want}\n"), "{line}");
        }
        let o =
            Command::new("bash").arg(t.join("run/psboot-kernel/start.sh")).arg(t.join("root/init")).output().unwrap();
        assert_eq!(o.stdout, b"up\n");
        assert!(t.join("run/psboot-kernel/start.sh").exists());
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn a_script_of_busybox() {
        let file = std::env::temp_dir().join(format!("bundle-boot-busybox-{}", std::process::id()));
        let ucode = write([Entry::new("kernel/x86/microcode/GenuineIntel.bin", FILE | 0o644, b"abc")]).unwrap();
        let with = |init: &[u8]| {
            write([Entry::new("bin/busybox", FILE | 0o755, &[1; 70001]), Entry::new("init", FILE | 0o755, init)])
                .unwrap()
        };
        let zstd = |b: &[u8]| ruzstd::encoding::compress_to_vec(b, ruzstd::encoding::CompressionLevel::Fastest);
        let busybox = with(b"#!/bin/busybox sh\nexec switch_root /newroot /init\n");
        for (b, is) in [
            (ucode.clone(), Some(false)),
            ([&ucode[..], &[0; 8], &busybox].concat(), Some(true)),
            ([&ucode[..], &zstd(&busybox)].concat(), Some(true)),
            (zstd(&with(b"#!/bin/sh\n")), Some(false)),
            (with(b"\x7fELF"), Some(false)),
            (b"\x1f\x8b gzip".to_vec(), None),
        ] {
            fs::write(&file, &b).unwrap();
            assert_eq!(is_init(&file).ok(), is, "{} bytes", b.len());
        }
        fs::remove_file(file).unwrap();
    }
}
