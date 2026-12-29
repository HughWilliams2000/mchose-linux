#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Capture USB traffic for a MCHOSE device through Linux usbmon.
# This is the Linux-only replacement for Windows USBPcap.
#
# Usage (run from the repository root):
#   sudo tools/usbmon-capture.sh
#   sudo tools/usbmon-capture.sh captures/manual-test.pcapng
#
# The resulting pcapng is filtered later in Wireshark. This script does not
# send any HID commands.
set -euo pipefail

if [ "$(id -u)" -ne 0 ]; then
    printf 'Run as root so usbmon can be loaded and captured: sudo %s\n' "$0" >&2
    exit 1
fi

capture_tool=""
if command -v tshark >/dev/null 2>&1; then
    capture_tool="tshark"
elif command -v dumpcap >/dev/null 2>&1; then
    capture_tool="dumpcap"
else
    printf 'tshark or dumpcap is required. Install one with:\n  sudo apt install tshark wireshark-common\n' >&2
    exit 1
fi

if ! command -v modprobe >/dev/null 2>&1; then
    printf 'modprobe not found; install kmod and a kernel with usbmon support.\n' >&2
    exit 1
fi

modprobe usbmon

busnum=""
for entry in /sys/bus/usb/devices/*; do
    [ -r "$entry/idVendor" ] || continue
    [ -r "$entry/idProduct" ] || continue
    [ -r "$entry/busnum" ] || continue

    vendor="$(tr -d '\n' < "$entry/idVendor")"
    product="$(tr -d '\n' < "$entry/idProduct")"
    if [ "$vendor" = "3837" ] && { [ "$product" = "2020" ] || [ "$product" = "3033" ]; }; then
        busnum="$(tr -d '\n' < "$entry/busnum")"
        break
    fi
done

if [ -z "$busnum" ]; then
    printf 'No MCHOSE USB device (3837:2020 or 3837:3033) found.\n' >&2
    printf 'Connect the keyboard or 2.4G receiver, run "lsusb", then retry.\n' >&2
    exit 1
fi

if [ ! -d /sys/kernel/debug/usb/usbmon ]; then
    printf 'The usbmon debugfs directory is not visible.\n' >&2
    printf 'Try: sudo mount -t debugfs none /sys/kernel/debug\n' >&2
    printf 'Then rerun this script.\n' >&2
    exit 1
fi

output="${1:-captures/mchose-usb-$(date -u +%Y%m%dT%H%M%SZ).pcapng}"
output_dir="$(dirname "$output")"
mkdir -p "$output_dir"

printf 'Capturing with %s on bus %s to %s\n' "$capture_tool" "$busnum" "$output"
printf 'Perform one UI action in Chrome, then press Ctrl+C to stop.\n'
printf 'Remember to call mchoseHid.mark("...") around the same action.\n'
printf 'Note: usbmon records the whole bus, so other USB devices on bus %s may\n' "$busnum"
printf 'appear in the capture. Keep the file in captures/ (ignored by git), filter\n'
printf 'it down to the MCHOSE device, and never attach raw captures publicly.\n\n'

if [ "$capture_tool" = "tshark" ]; then
    tshark -i "usbmon${busnum}" -w "$output"
else
    dumpcap -i "usbmon${busnum}" -w "$output" -q
fi

if [ -n "${SUDO_USER:-}" ] && [ "${SUDO_USER}" != "root" ]; then
    chown "${SUDO_USER}:" "$output" 2>/dev/null || true
    chown "${SUDO_USER}:" "$output_dir" 2>/dev/null || true
fi

printf '\nSaved: %s\n' "$output"
