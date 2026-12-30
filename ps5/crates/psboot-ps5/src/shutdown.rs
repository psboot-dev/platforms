//! What systemd says of the shutdown it is in: its reboot parameter, whether it is a poweroff, and whether the
//! firmware's setup was asked for.
use psboot::log;
use psboot_rt::efivar;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Where systemd keeps the parameter of `systemctl reboot <param>`.
pub const PARAM: &str = "/run/systemd/reboot-param";

/// The targets a shutdown ends in.
const OFF: [&str; 2] = ["poweroff.target", "halt.target"];
const AGAIN: [&str; 2] = ["reboot.target", "kexec.target"];

/// Whether systemd is going down to a poweroff or halt, not a reboot, from `systemctl show -p Id -p Job` of
/// those targets: a unit's properties on a line each, an empty line between units, Job= a number when one is
/// queued for it.
fn powering_off(show: &str) -> bool {
    let queued = |names: &[&str]| {
        show.split("\n\n").any(|unit| {
            let value = |key: &str| unit.lines().find_map(|l| l.strip_prefix(key));
            value("Job=").is_some_and(|j| !j.is_empty()) && value("Id=").is_some_and(|id| names.contains(&id))
        })
    };
    queued(&OFF) && !queued(&AGAIN)
}

/// [`powering_off`] of this system, as systemctl tells it.
pub fn powers_off() -> bool {
    let targets = Command::new("systemctl").args(["show", "-p", "Id", "-p", "Job"]).args(OFF).args(AGAIN).output();
    targets.is_ok_and(|o| powering_off(&String::from_utf8_lossy(&o.stdout)))
}

/// OsIndications' boot into the firmware's setup.
const BOOT_TO_FW_UI: u64 = 1;

/// Whether the OS asked for the firmware's setup (`systemctl reboot --firmware-setup`): OsIndications, at `var`,
/// with BOOT_TO_FW_UI, which is cleared so that the next boot does not ask again.
fn firmware_setup(var: &Path) -> bool {
    let Some((attr, value)) = fs::read(var).ok().and_then(|v| Some((v.get(..4)?.to_vec(), v.get(4..12)?.to_vec())))
    else {
        return false;
    };
    let asked = u64::from_le_bytes(value.try_into().unwrap_or_default());
    if asked & BOOT_TO_FW_UI == 0 {
        return false;
    }
    let rest = asked & !BOOT_TO_FW_UI;
    let cleared =
        if rest == 0 { efivar::unset(var) } else { efivar::set(var, &[attr, rest.to_le_bytes().to_vec()].concat()) };
    if let Err(e) = cleared {
        log!("cannot clear OsIndications: {e}");
    }
    true
}

/// [`firmware_setup`] of this system's OsIndications.
pub fn firmware_setup_asked() -> bool {
    firmware_setup(&efivar::path(&efivar::name("OsIndications", efivar::GLOBAL)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_setup_asked() {
        let d = std::env::temp_dir().join(format!("psboot-efivars-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let var = d.join(format!("OsIndications-{}", efivar::GLOBAL));
        let value = |n: u64| [&efivar::NV_BS_RT.to_le_bytes()[..], &n.to_le_bytes()].concat();
        assert!(!firmware_setup(&var), "no variable");
        fs::write(&var, value(4)).unwrap();
        assert!(!firmware_setup(&var));
        assert_eq!(fs::read(&var).unwrap(), value(4), "other indications stay");
        fs::write(&var, value(BOOT_TO_FW_UI | 4)).unwrap();
        assert!(firmware_setup(&var));
        assert_eq!(fs::read(&var).unwrap(), value(4), "only the setup's bit cleared");
        fs::write(&var, value(BOOT_TO_FW_UI)).unwrap();
        assert!(firmware_setup(&var));
        assert!(!var.exists(), "nothing else asked: removed");
        fs::write(&var, [7, 0, 0, 0, 1]).unwrap();
        assert!(!firmware_setup(&var), "too short");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn poweroff() {
        let show = |jobs: [&str; 4]| {
            let unit = |(id, job): (&&str, &str)| format!("Id={id}\nJob={job}\n");
            OFF.iter().chain(&AGAIN).zip(jobs).map(unit).collect::<Vec<_>>().join("\n")
        };
        assert!(powering_off(&show(["1203", "", "", ""])));
        assert!(powering_off(&show(["", "7", "", ""])));
        assert!(!powering_off(&show(["", "", "1180", ""])));
        assert!(!powering_off(&show(["", "", "", "90"])));
        assert!(!powering_off(&show(["12", "", "13", ""])));
        // `systemctl stop` by hand, or no systemd: loaded as before.
        assert!(!powering_off(&show(["", "", "", ""])));
        assert!(!powering_off(""));
        assert!(powering_off("Job=5\nId=halt.target\n\nId=reboot.target\n"), "no Job= line for none");
    }
}
