#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later

# Refresh udev so the attached MCHOSE device gets its session ACL without a
# reboot. Failure is non-fatal: the package is still installed and the rule
# will be picked up on the next boot or manual udevadm trigger.
if command -v udevadm >/dev/null 2>&1; then
    udevadm control --reload-rules >/dev/null 2>&1 || true
    udevadm trigger --subsystem-match=hidraw >/dev/null 2>&1 || true
fi
exit 0
