#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Read-only environment check for MCHOSE Linux development on Debian 13.
# Run this on the machine that has the real keyboard attached; it does not
# open /dev/hidraw* or change any device setting.
set -u

script_dir="$(cd "$(dirname "$0")" && pwd)"
repo_root="$(cd "$script_dir/.." && pwd)"

section() {
    printf '\n== %s ==\n' "$1"
}

section "Host"
if [ -r /etc/os-release ]; then
    # shellcheck disable=SC1091
    . /etc/os-release
    printf '%s\n' "${PRETTY_NAME:-unknown}"
else
    printf 'unknown\n'
fi
printf 'architecture: %s\n' "$(uname -m)"
printf 'kernel: %s\n' "$(uname -r)"

section "Rust"
if command -v rustc >/dev/null 2>&1; then
    rustc --version
    cargo --version
    printf 'required: Rust >= 1.92 (Tauri 2.13.1)\n'
else
    printf 'rustc/cargo not found in PATH\n'
fi
if command -v cargo >/dev/null 2>&1; then
    cargo tauri --version 2>/dev/null || printf 'Tauri CLI not installed (cargo install tauri-cli --version 2.13.1 --locked)\n'
fi

section "Chrome"
if command -v google-chrome-stable >/dev/null 2>&1; then
    google-chrome-stable --version
elif command -v google-chrome >/dev/null 2>&1; then
    google-chrome --version
else
    printf 'google-chrome-stable/google-chrome not found in PATH\n'
fi

section "hidraw nodes (read-only sysfs metadata)"
found_hidraw=0
for node in /dev/hidraw*; do
    [ -e "$node" ] || continue
    found_hidraw=1
    name="$(basename "$node")"
    printf '%s  ' "$node"
    ls -l "$node" 2>/dev/null | awk '{print $1, $3, $4}'
    uevent="/sys/class/hidraw/$name/device/uevent"
    if [ -r "$uevent" ]; then
        grep -E '^(HID_ID|HID_NAME)=' "$uevent" || true
    fi
    descriptor="/sys/class/hidraw/$name/device/report_descriptor"
    if [ -r "$descriptor" ]; then
        printf '  report_descriptor: %s bytes\n' "$(wc -c < "$descriptor")"
    fi
done
if [ "$found_hidraw" -eq 0 ]; then
    printf 'no /dev/hidraw* nodes found\n'
fi

section "MCHOSE USB devices"
if command -v lsusb >/dev/null 2>&1; then
    lsusb -d 3837:2020 2>/dev/null || true
    lsusb -d 3837:3033 2>/dev/null || true
else
    printf 'lsusb not found; install usbutils\n'
fi

section "udev rule"
for rule in /etc/udev/rules.d/70-mchose.rules /usr/lib/udev/rules.d/70-mchose.rules; do
    if [ -r "$rule" ]; then
        printf 'found: %s\n' "$rule"
        if [ -r "$repo_root/udev/70-mchose.rules" ] && cmp -s "$repo_root/udev/70-mchose.rules" "$rule"; then
            printf '  matches udev/70-mchose.rules\n'
        fi
    fi
done

section "Capture tooling"
if command -v tshark >/dev/null 2>&1; then
    tshark --version | head -1
else
    printf 'tshark not found (optional; usbmon-capture.sh falls back to dumpcap)\n'
fi
if command -v dumpcap >/dev/null 2>&1; then
    printf 'dumpcap: %s\n' "$(command -v dumpcap)"
else
    printf 'dumpcap not found\n'
fi
if command -v wireshark >/dev/null 2>&1; then
    wireshark --version | head -1
fi
if id -nG 2>/dev/null | tr ' ' '\n' | grep -qx wireshark; then
    printf 'user is in the wireshark group\n'
else
    printf 'user is not in the wireshark group\n'
fi
if command -v mountpoint >/dev/null 2>&1 && mountpoint -q /sys/kernel/debug; then
    printf 'debugfs: mounted at /sys/kernel/debug\n'
else
    printf 'debugfs: not mounted (sudo mount -t debugfs none /sys/kernel/debug)\n'
fi
if [ -d /sys/kernel/debug/usb/usbmon ]; then
    printf 'usbmon debugfs path: present\n'
else
    printf 'usbmon debugfs path: not present (run: sudo modprobe usbmon)\n'
fi

section "GitHub SSH (optional)"
if [ "${1:-}" = "--ssh" ]; then
    ssh -T git@github.com 2>&1 || true
else
    printf 'run with --ssh to test: ssh -T git@github.com\n'
fi

section "Recommended next step"
cat <<'EOF'
1. Install the udev rule and replug the keyboard:
   sudo cp udev/70-mchose.rules /etc/udev/rules.d/70-mchose.rules
   sudo udevadm control --reload-rules
   sudo udevadm trigger --subsystem-match=hidraw
2. Open the official WebHID page in Chrome:
   https://www.mchose.com.cn/#/connectDevice
3. Follow the maintainer-local docs/03-linux-webhid-guide.md (not tracked) and
   paste tools/webhid-logger.js in DevTools.
4. Read-only polling needs no root: save the log with mchoseHid.save() and
   analyse it offline:
   cargo run -p mchose-cli -- replay ~/Downloads/mchose-webhid-<stamp>.json
   Only the optional usbmon cross-check needs sudo (tools/usbmon-capture.sh).
EOF
