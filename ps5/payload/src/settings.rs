//! The settings, /data/psboot.conf: what the page saves and the installer gets.
use crate::config::{CONF, DATA_DIR};
use crate::{log, sys};
use ps5_platform::cmdline;
use ps5_platform::root::M2_ROOT;
use psboot_images::settings::{self as conf, TARGET, USB_SIZE};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The M.2 SSD's root: label= in the settings, else ps5root-m2.
fn root() -> String {
    format!("LABEL={}", conf::get(&conf(), conf::LABEL).unwrap_or(M2_ROOT))
}

fn conf_path() -> PathBuf {
    sys(CONF)
}

/// A folder for the boot files: under /data/, plain characters.
pub fn valid_data_dir(d: &str) -> bool {
    d.starts_with("/data/")
        && !d.split('/').any(|c| c == ".." || c == ".")
        && d.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_./".contains(&c))
}

/// data_dir= in the settings `conf`, with a slash at the end.
pub fn data_dir_of(conf: &str) -> String {
    let d = conf::get(conf, "data_dir").filter(|d| valid_data_dir(d)).unwrap_or(DATA_DIR);
    format!("{}/", d.trim_end_matches('/'))
}

pub fn data_dir_str() -> String {
    data_dir_of(&conf())
}

pub fn data_dir() -> PathBuf {
    sys(&data_dir_str())
}

/// A cmdline.txt with the M.2 SSD's root unless it names one.
pub fn with_root(text: &str) -> String {
    match cmdline::get(text, cmdline::ROOT) {
        Some(_) => format!("{}\n", text.trim_end()),
        None => format!("{}\n", cmdline::set(text, cmdline::ROOT, &root())),
    }
}

/// A cmdline.txt that boots the root the installer makes: label= when set, else as [`with_root`].
pub fn with_label(text: &str) -> String {
    match conf::get(&conf(), conf::LABEL) {
        Some(_) => format!("{}\n", cmdline::set(text, cmdline::ROOT, &root())),
        None => with_root(text),
    }
}

/// The text of `file`, None without one: a file that cannot be read is not written over as one that is not there.
pub fn text_of(file: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

/// The settings' key=value lines.
pub fn conf() -> String {
    let text = std::fs::read_to_string(conf_path()).unwrap_or_default();
    lines(&text)
}

fn lines(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && l.contains('='))
        .map(|l| format!("{l}\n"))
        .collect()
}

pub fn install_conf() -> Result<(String, String), String> {
    let conf = conf();
    let image = conf::get(&conf, conf::IMAGE).map(str::to_string);
    image.map(|i| (conf, i)).ok_or_else(|| "no image picked for the M.2 SSD (image= in /data/psboot.conf)".into())
}

/// Settings that stay in /data/psboot.conf: Linux gets the time and PS5 OS's Wi-Fi in memory ([`crate::handoff`]).
const NOT_FOR_INSTALLER: [&str; 7] =
    [conf::TIME, conf::WIFI_SSID, conf::WIFI_PSK, "lan_token", "boot_follow", "boot", "data_dir"];

/// The disk the installer installs on, always named in its settings: it does not guess.
#[derive(Clone, Copy)]
pub enum InstallTarget {
    M2,
    /// The USB drive with a ps5root partition, or, given its size in bytes, the one USB drive of that size, which
    /// the installer partitions when it has no ps5root.
    Usb(Option<u64>),
}

/// The installer's settings from the payload's, without the Wi-Fi, for `target`.
pub fn installer(conf: &str, target: InstallTarget) -> String {
    let mut text = conf::without(conf, &[&NOT_FOR_INSTALLER[..], &[TARGET, USB_SIZE]].concat());
    text += &match target {
        InstallTarget::M2 => format!("{TARGET}=m2\n"),
        InstallTarget::Usb(None) => format!("{TARGET}=usb\n"),
        InstallTarget::Usb(Some(size)) => format!("{TARGET}=usb\n{USB_SIZE}={size}\n"),
    };
    text
}

/// Whether a request from another device needs the code on the PS5 screen: lan_token=0 turns it off.
pub fn lan_token(conf: &str) -> bool {
    conf::get(conf, "lan_token") != Some("0")
}

/// Whether /data's boot files are replaced when they are not those `boot=` names: boot_follow=1 turns it on.
pub fn boot_follow(conf: &str) -> bool {
    conf::on(conf, "boot_follow")
}

/// What the page saves; a key it leaves out stays as it is, and an empty one goes.
#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    image: Option<String>,
    boot: Option<String>,
    filesystem: Option<String>,
    backend: Option<String>,
    label: Option<String>,
    data_dir: Option<String>,
    usb_data_gib: Option<String>,
    lan_token: Option<bool>,
    boot_follow: Option<bool>,
}

impl Settings {
    /// Whether it turns the code for other devices on or off.
    pub fn sets_lan_token(&self) -> bool {
        self.lan_token.is_some()
    }

    /// Each key with its value as the file has it.
    fn values(&self) -> [(&'static str, Option<String>); 9] {
        let trim = |v: &Option<String>| v.as_deref().map(|v| v.trim().to_string());
        [
            (conf::IMAGE, self.image.as_deref().map(crate::images::normalize)),
            ("boot", trim(&self.boot)),
            (conf::FILESYSTEM, trim(&self.filesystem)),
            (conf::BACKEND, trim(&self.backend)),
            (conf::LABEL, trim(&self.label)),
            ("data_dir", trim(&self.data_dir)),
            (conf::USB_DATA_GIB, trim(&self.usb_data_gib)),
            // On unless turned off.
            ("lan_token", self.lan_token.map(|on| if on { "" } else { "0" }.to_string())),
            ("boot_follow", self.boot_follow.map(|on| if on { "1" } else { "" }.to_string())),
        ]
    }
}

fn remove(lines: &mut Vec<String>, key: &str) {
    lines.retain(|l| l.split_once('=').is_none_or(|(k, _)| k.trim() != key));
}

pub fn save(settings: &Settings) -> Result<(), String> {
    let values = settings.values();
    // Over the read and the replace: two saves at once would each drop the other's key.
    static SAVE: Mutex<()> = Mutex::new(());
    let _one = SAVE.lock().unwrap();
    let path = conf_path();
    let mut lines: Vec<String> = text_of(&path)?.unwrap_or_default().lines().map(str::to_string).collect();
    for (key, v) in values {
        let Some(v) = v else { continue };
        conf::check(key, &v)?;
        if key == "data_dir" && !v.is_empty() && !valid_data_dir(&v) {
            return Err(format!("folder {v}: under /data/, letters, digits, -, _, . or /"));
        }
        remove(&mut lines, key);
        if !v.is_empty() {
            lines.push(format!("{key}={v}"));
        }
    }
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    ps5_platform::replace(&path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
    log(&format!("saved {}", path.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_without_what_is_no_setting() {
        assert_eq!(lines("  image=a \r\n# x\n\nlabel=my root  \nnoise\n"), "image=a\nlabel=my root\n");
    }

    #[test]
    fn the_payloads_own_settings_are_not_the_installers() {
        let own = "wifi_psk=p\nboot=pr-7\ndata_dir=/data/x\n";
        assert_eq!(installer(&format!("image=a\n{own}"), InstallTarget::M2), "image=a\ntarget=m2\n");
    }
}
