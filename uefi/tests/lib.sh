# shellcheck shell=bash
# For uefi/tests/shim.sh and pc/tests/bios.sh: psboot.efi's parts, a system to boot from them, and QEMU.
# Sets W, removed at the end. EFI=<psboot.efi>, LINUX_EFI=<its Linux, when that is another file> and
# OUT=<directory for the logs> are the script's; CPU=<QEMU's>.
W="$(mktemp -d)"
trap 'jobs -p | xargs -r kill 2> /dev/null || :; rm -rf "$W"' EXIT
mkdir -p "$OUT"
arch="${ARCH:-x86_64}"
CON=ttyS0 OBJCOPY=objcopy
# Emulated, on the oldest x86-64 CPU: under KVM the guest runs instructions that its CPU does not name.
QEMU=(qemu-system-x86_64 -cpu "${CPU:-qemu64}")
if [ "$arch" = aarch64 ]; then
    CON=ttyAMA0 QEMU=(qemu-system-aarch64 -M virt -cpu cortex-a72)
    [ "$(uname -m)" = aarch64 ] || OBJCOPY=aarch64-linux-gnu-objcopy
fi
for s in linux initrd; do "$OBJCOPY" -O binary --only-section=".$s" "${LINUX_EFI:-$EFI}" "$W/$s"; done
truncate -s %4 "$W/initrd"

# A compressed archive of the directory <dir>: its files win over those of an initrd before it.
archive() { # <dir> <out>
    (cd "$1" && find . -mindepth 1 | cpio -o -H newc --quiet) | zstd -q > "$2"
    truncate -s %4 "$2"
}

# The system: psboot's kernel, and its initrd with an init that says what the kernel was given.
mkdir -p "$W/system"
cat > "$W/system/init" <<'EOF'
#!/bin/busybox sh
/bin/busybox --install -s /bin
mount -t proc proc /proc && mount -t sysfs sys /sys
echo 1 > /proc/sys/kernel/printk
sleep 1
for f in /more-*; do [ ! -e "$f" ] || echo "TEST-MORE ${f#/more-}"; done
if mount -t efivarfs efivarfs /sys/firmware/efi/efivars; then
    f=/sys/firmware/efi/efivars/LoaderTimeInitUSec-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f
    [ ! -e $f ] || echo "TEST-INIT-USEC $(tail -c +5 $f | tr -d '\0')"
fi
echo "TEST-FINAL $(cat /proc/cmdline)"
sleep 1
poweroff -f
EOF
chmod 755 "$W/system/init"
archive "$W/system" "$W/system.zst"
cat "$W/initrd" "$W/system.zst" > "$W/final.img"

# The BLS entry <name>, its files in the directory <dir> of the file system.
entry() { # <name> [<dir>]
    printf '%s\n' "title $1" "linux ${2:-}/vmlinuz" "initrd ${2:-}/final.img" "options console=$CON test=$1"
}

qemu() { # <name> <QEMU's arguments>...: until it is off
    timeout "${TIMEOUT:-300}" "${QEMU[@]}" -m 2048 -no-reboot -display none -serial "file:$OUT/$1.log" "${@:2}" ||
        echo "$1: QEMU ended with $?"
}

fail() { # <name> <why>
    echo "$1: $2"
    tail -c 3000 "$OUT/$1.log" | tr -cd '\11\12\40-\176'
    exit 1
}
booted() { # <name> <what the system's command line has>
    grep -aqE "TEST-FINAL .*$2" "$OUT/$1.log" || fail "$1" "no system with '$2'"
}
# The kernels that U-Boot's UEFI started, psboot's own too.
by_uboot() { # <name> <how many>
    [ "$(grep -acE 'efi: EFI v.* by Das U-Boot' "$OUT/$1.log")" = "$2" ] || fail "$1" "not $2 kernels under U-Boot's UEFI"
}
