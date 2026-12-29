#!/bin/bash
# A kernel bundle under a bootc install (composefs, systemd-boot) in QEMU, by psboot's own test runs (tests/qemu/ of its
# checkout): the install's /var has a bundle of another kernel, whose symbol the image's own kernel does not set. psboot
# boots it with the image's initramfs, the bundle's archive and a file of the ESP it was started from (as a Mac's
# vendorfw); the OS comes up on it with the bundle's modules on /usr/lib/modules, its firmware, its run files and its
# units, SELinux enforcing without denials. Its psbootctl takes the entry's boot counter off, bootupd is skipped, and its
# first user is made. Then on the one kept before it, by "Previous kernel" among the entry's versions, and by itself when
# the new one fails twice. Last, bootc switch.
# Usage: bundle/tests/bootc.sh <psboot, static> <dir with a kernel and its modules, as psboot's tests/qemu.sh has it> <out>
# Needs sudo (loop devices), PSBOOT_SRC=<psboot's checkout>, BOOTC_DISK=<its tests/bootc-install.sh's composefs disk>,
# BUNDLE_MODULES=<modules, <version>/vmlinuz and its modules>, OVMF=<OVMF_CODE.fd>, BUNDLE_MAKE=<bundle-make>,
# PSBOOTCTL=<psbootctl>, STUB=<psboot-stub>; KVM=1: /dev/kvm.
# shellcheck disable=SC2034 # psboot's scripts, sourced here, use the variables
set -euo pipefail
PSBOOT="$(realpath "$1")" TREE="$(realpath "$2")" OUT="$(realpath -m "$3")"
HERE="$(realpath "$PSBOOT_SRC")/tests"
BUSYBOX="${BUSYBOX:-$(command -v busybox)}"
t() { cargo run -q --locked --manifest-path "$HERE/../Cargo.toml" -p psboot-test -- "$@"; }
b() { cargo run -q --locked --manifest-path "$HERE/../Cargo.toml" -p psboot-build -- "$@"; }
W="$(mktemp -d)"
trap 'kill "$(cat "$W/pid" 2>/dev/null)" 2>/dev/null || true; rm -rf "$W"' EXIT
mkdir -p "$OUT"
for f in setup images disks run; do
    # shellcheck source=/dev/null
    . "$HERE/qemu/$f.sh"
done
b="$W/bundle"
rm -rf "$b" && mkdir -p "$b/run/systemd/system/multi-user.target.wants" "$b/esp/vendorfw"
cat > "$b/run/psboot-test.sh" <<'CHECKS'
exec >/dev/ttyS0 2>&1
k="$(uname -r)"
to=/var/lib/psboot/test-switch
if [ -e "$to" ]; then
    image="$(cat "$to")"
    if [ "$(bootc status --format json | jq -r .status.booted.image.image.image)" = "$image" ]; then
        echo "PSBOOT-TEST due $(systemctl is-active psboot-kernel-due.timer)"
        systemctl start psboot-kernel-update.service
        [ -e /var/lib/psboot/kernel.due ] || echo "PSBOOT-TEST due no more"
        systemctl start bootc-fetch-updates.service
        # systemd forgets a unit that is done and gives defaults for it: the journal has how it ended.
        journalctl --sync
        journalctl -b -o cat -u bootc-fetch-updates.service | tail -n 3 | sed "s/^/PSBOOT-TEST fetch-log /"
        echo "PSBOOT-TEST fetch $(journalctl -b -o cat -u bootc-fetch-updates.service | grep -c "^Finished ")"
        echo "PSBOOT-TEST switched to $image on $k"
        systemctl --no-block poweroff
    else
        nm-online -q -t 60
        rm -f /var/lib/psboot/test-update
        bootc switch --quiet "$image" || { systemctl --no-block poweroff; exit; }
        for _ in $(seq 30); do [ ! -e /var/lib/psboot/test-update ] || break; sleep 1; done
        echo "PSBOOT-TEST staged update $(cat /var/lib/psboot/test-update) due $(ls /var/lib/psboot/kernel.due)"
        systemctl --no-block reboot
    fi
    exit
fi
echo "PSBOOT-TEST uname $k"
echo "PSBOOT-TEST modules $(findmnt -n -o SOURCE /usr/lib/modules)"
systemctl restart psboot-kernel.service
echo "PSBOOT-TEST binds $(grep -c ' /usr/lib/modules ' /proc/self/mountinfo)"
for m in dummy tun veth; do
    [ -n "$(find "/usr/lib/modules/$k" -name "$m.ko*")" ] || continue
    modprobe "$m" && grep -q "^$m " /proc/modules && echo "PSBOOT-TEST modprobe $m"
    break
done
# A system extension with that module, merged and taken off again.
x=/run/extensions/psboot-test
mkdir -p "$x/usr/lib/extension-release.d" "$x/usr/lib/modules/$k/extra"
echo ID=_any > "$x/usr/lib/extension-release.d/extension-release.psboot-test"
cp "$(modinfo -n "$m")" "$x/usr/lib/modules/$k/extra/"
chcon -R --reference=/usr "$x/usr"
systemctl reload-or-restart systemd-sysext.service
echo "PSBOOT-TEST extension on $(stat -c '%n %C' "$(modinfo -n "$m")")"
rm -r "$x"
systemctl reload-or-restart systemd-sysext.service
echo "PSBOOT-TEST extension off $(modinfo -n "$m")"
echo "PSBOOT-TEST selinux $(getenforce 2>/dev/null)"
echo "PSBOOT-TEST label $(stat -c %C "$(modinfo -n "$m")" 2>/dev/null)"
echo "PSBOOT-TEST digests $(cat /run/psboot-kernel/digests)"
echo "PSBOOT-TEST tries $(cat /var/lib/psboot/kernel/tries)"
systemctl start psboot-kernel-hook.service
echo "PSBOOT-TEST hook $(systemctl is-active psboot-kernel-hook.service) $(cat /var/lib/psboot/test-hook)"
[ -s /run/psboot-kernel/firmware/psboot-test.fw ] && echo "PSBOOT-TEST esp file"
mkdir -p /var/nix && mount --bind /var/nix /nix && touch /nix/x
echo "PSBOOT-TEST mkdir $(ls /var/nix) $(ls -d /psboot-test) $(touch /psboot-test/x 2>/dev/null || echo read-only)"
echo "PSBOOT-TEST units $(systemctl is-active psboot-kernel-staged.path) $(systemctl is-active psboot-kernel-due.timer)" \
    "$(systemctl is-enabled psboot-kernel-update.timer bootc-fetch-updates.timer | xargs)"
# Without network-online.target: QEMU's NetworkManager starts hostnamed, whose socket Fedora's policy denies.
systemctl start --job-mode=ignore-dependencies psboot-kernel-update.service
echo "PSBOOT-TEST update $(cat /var/lib/psboot/test-update 2>/dev/null)"
systemctl start psboot-bless.service
echo "PSBOOT-TEST bless $(/run/psboot-kernel/bin/psbootctl bless status) health $(systemctl is-active psboot-health.service)"
echo "PSBOOT-TEST bootupd $(systemctl show -P ConditionResult bootloader-update.service)"
# What the console asks for, here by hand: the unit is off (PSBOOT_BUNDLE_CMDLINE=).
printf '%s\n' 'no name' x x tester 'psboot 42' other tester 'psboot 42' 'psboot 42' | sh /run/psboot-kernel/first-user.sh
echo "PSBOOT-TEST user $(id -Gn tester) $(ls -Zd /home/tester/) $(grep -c '^tester:\$' /etc/shadow)"
sh /run/psboot-kernel/first-user.sh </dev/null && echo "PSBOOT-TEST user not asked again"
# Denials that stood: Fedora's permissive domains (bootupd_t) only log theirs.
journalctl -b -o cat | grep 'avc:  denied' | grep -v 'permissive=1' | sed 's/^/PSBOOT-TEST avc /'
# After the denials: bootc tries a label that is none with chcon, which logs one.
echo "PSBOOT-TEST bootc $(bootc status --format json | jq -r '.status.booted != null')"
systemctl list-units --failed --no-legend --plain | sed 's/^/PSBOOT-TEST failed /'
echo "PSBOOT-TEST done"
sleep 1
systemctl --no-block poweroff
CHECKS
printf '%s\n' '[Unit]' 'After=multi-user.target psboot-kernel-good.service' '[Service]' Type=oneshot 'ExecStart=/bin/bash /run/psboot-test.sh' \
    > "$b/run/systemd/system/psboot-test.service"
ln -s ../psboot-test.service "$b/run/systemd/system/multi-user.target.wants/"
# Empty, so masked: a getty that starts hangs the console up under the checks' lines.
: > "$b/run/systemd/system/serial-getty@ttyS0.service"
printf '#!/bin/sh\necho "$*" > /var/lib/psboot/test-update\n' > "$b/update"
printf '#!/bin/sh\necho "$*" >> /var/lib/psboot/test-hook\n' > "$b/hook"
echo firmware > "$b/esp/vendorfw/psboot-test.fw"
(cd "$b/esp" && find vendorfw | cpio -o -H newc -R 0:0 --quiet) > "$W/psboot-test.cpio"
echo systemd.firstboot=no > "$b/cmdline"
PSBOOT_BUNDLE_NATIVE=CONFIG_PSBOOT_TEST_NATIVE PSBOOT_BUNDLE_RUN="$b/run" PSBOOT_BUNDLE_UPDATER="$b/update" \
    PSBOOT_BUNDLE_ESP=psboot-test.cpio PSBOOT_BUNDLE_CMDLINE="$b/cmdline" PSBOOT_BUNDLE_FILES="$b/hook" \
    PSBOOT_BUNDLE_PSBOOTCTL="$PSBOOTCTL" \
    "$BUNDLE_MAKE" "$BUNDLE_MODULES" "$b/out"
cp --sparse=always "$BOOTC_DISK" "$W/bundle.img"
# In a subshell, whose trap leaves no mount and no loop device when a step fails.
on_each() ( # <shell commands, in each file system of the install>
    loop="$(sudo losetup -P --show -f "$W/bundle.img")"
    trap 'sudo umount "$b/m" 2>/dev/null || :; sudo losetup -d "$loop"' EXIT
    mkdir -p "$b/m"
    for p in "$loop"p*; do
        sudo mount "$p" "$b/m" 2>/dev/null || continue
        (cd "$b/m" && sudo sh -ec "$1")
        sudo umount "$b/m"
    done
)
in_var() { # <shell commands, in the install's /var/lib/psboot>
    on_each "[ -d composefs ] || exit 0; mkdir -p state/os/default/var/lib/psboot; cd state/os/default/var/lib/psboot; $1"
}
in_var "for k in kernel kernel.previous; do mkdir \$k; cp '$b/out'/* \$k/; chmod +x \$k/hook; echo sha256:\$k > \$k/digests; done"
# The entry with a counter, which the bundle's psbootctl takes off.
# Its composefs root gets directories.
# shellcheck disable=SC2016
on_each 'for f in loader/entries/*.conf; do [ ! -f "$f" ] ||
    { sed -i "/^options /s|$| psboot.mkdir=/nix,/usr,/psboot-test|" "$f"; mv "$f" "${f%.conf}+3.conf"; }; done'
want="$(cat "$b/out/release")"
BOOTC_DISK="$W/bundle.img" SNAPSHOT=off ESP_FILE="$W/psboot-test.cpio" FW=uefi \
    run bundle "PSBOOT-TEST done" "psboot.root=LABEL=EFI-SYSTEM psboot.count=always"
log="$(said bundle)"
grep -a "PSBOOT-TEST\|psboot: .*kernel" <<<"$log"
check() { grep -aq "$1" <<<"$log" || { echo "bundle: $2"; exit 1; }; }
check "psboot: .*: booting the kernel in its /var/lib/psboot/kernel[[:space:]]*$" "psboot did not boot the bundle"
check "PSBOOT-TEST digests sha256:kernel[[:space:]]*$" "the system does not know its bundle"
check "psboot: the kernel $want is new: try 1 of 2" "the new bundle's boot was not counted"
check "PSBOOT-TEST tries good" "the bundle was not marked good"
check "PSBOOT-TEST hook active good /[[:space:]]*$" "the platform's hook was not told once"
check "PSBOOT-TEST uname $want" "not booted on $want"
check "PSBOOT-TEST modules .*psboot-kernel/modules" "/usr/lib/modules is not the bundle's"
check "PSBOOT-TEST binds 1[[:space:]]*$" "the modules are bound again when psboot-kernel.service runs again"
check "PSBOOT-TEST extension on .*/updates/below/extra/.*modules_object_t" "a system extension's module is not among the bundle's"
check "PSBOOT-TEST extension off .*/kernel/" "a system extension's module stays when the extension goes"
check "PSBOOT-TEST modprobe " "no module loaded from the bundle"
check "PSBOOT-TEST esp file" "the ESP's file is not in the bundle's firmware"
check "PSBOOT-TEST units active inactive disabled disabled" "no look for a staged image, or a timer that is not off"
check "PSBOOT-TEST mkdir x /psboot-test read-only" "no directories of psboot.mkdir= on the read-only root"
check "PSBOOT-TEST bootc true" "bootc does not know the image it runs under them"
check "PSBOOT-TEST update kernel" "the update service did not run the updater"
check "PSBOOT-TEST bless good health active" "the counted boot was not marked good"
check "PSBOOT-TEST bootupd no" "bootupd's update was not skipped"
check "PSBOOT-TEST user tester wheel .*:user_home_dir_t:.* 1[[:space:]]*$" "no first user"
check "PSBOOT-TEST user not asked again" "a first user asked for again"
if grep -aq "PSBOOT-TEST selinux Enforcing" <<<"$log"; then
    check "PSBOOT-TEST label .*modules_object_t" "the modules are not labeled as modules"
    ! grep -aq "PSBOOT-TEST avc " <<<"$log" || { echo "bundle: SELinux denials"; exit 1; }
fi
BOOTC_DISK="$W/bundle.img" ESP_FILE="$W/psboot-test.cpio" FW=uefi KEYS=m STEPS=" versions:end,ret" \
    run bundle-previous "PSBOOT-TEST digests sha256:kernel.previous" "psboot.root=LABEL=EFI-SYSTEM"
told bundle-previous "booting the kernel in its /var/lib/psboot/kernel.previous" ||
    { echo "bundle-previous: psboot did not boot the bundle kept"; exit 1; }
# A new kernel that panics: it has no init to run, and no root it can mount.
in_var "rm kernel/tries; echo rdinit=/psboot-test-none >> kernel/cmdline"
BOOTC_DISK="$W/bundle.img" SNAPSHOT=off RESTART=1 ESP_FILE="$W/psboot-test.cpio" FW=uefi \
    run bundle-fallback "PSBOOT-TEST digests sha256:kernel.previous" "psboot.root=LABEL=EFI-SYSTEM"
told bundle-fallback "the kernel $want is new: try 2 of 2" ||
    { echo "bundle-fallback: the new kernel was not tried twice"; exit 1; }
# The installed system's own bootc switches to another stock image, which comes up on the bundle still in /var.
image=quay.io/centos-bootc/centos-bootc:stream10
in_var "rm -r kernel; mv kernel.previous kernel; echo $image > test-switch"
BOOTC_DISK="$W/bundle.img" SNAPSHOT=off RESTART=1 FWD=8022 ESP_FILE="$W/psboot-test.cpio" FW=uefi \
    run bundle-switch "PSBOOT-TEST switched to $image on $want" "psboot.root=LABEL=EFI-SYSTEM"
for w in "staged update kernel due /var" "due active" "due no more" "fetch 1"; do
    told bundle-switch "PSBOOT-TEST $w" ||
        { echo "bundle-switch: no '$w'"; grep -a "PSBOOT-TEST" "$OUT/bundle-switch.log"; exit 1; }
done
rm -rf "$W/bundle.img" "$b"
