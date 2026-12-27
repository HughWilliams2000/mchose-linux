# Security policy

MCHOSE Linux is an unofficial community project. It talks to MCHOSE HID
devices on Linux and currently only performs **read-only** device enumeration.

## Reporting a vulnerability

- Use GitHub's private vulnerability reporting ("Report a vulnerability" on the
  repository Security tab) instead of a public issue.
- Do not include device serial numbers, USB captures of unrelated devices, or
  any other personal data. `mchose list --json` already prints `<redacted>`
  for device serials; do not pass `--full` in reports.

## What the project promises today

- No telemetry, no network access in the CLI or the desktop app, no auto-update.
- `/dev/hidraw*` nodes are never opened during enumeration; only sysfs metadata
  is read.
- No HID write commands, firmware updates, factory resets, or OTA commands are
  sent by this version.
- The udev rule grants `uaccess` only to MCHOSE hidraw nodes whose interface
  declares `bInterfaceProtocol == "00"` (configuration channels). Keyboard
  (`01`) and mouse (`02`) nodes stay root-only, so normal input keeps flowing
  through the Linux kernel drivers.
- Device serials (`HID_UNIQ`) are redacted by default in CLI output and are not
  rendered by the desktop UI.
- The desktop webview runs with a restrictive Content-Security-Policy and
  without any Tauri core or plugin permissions; its only IPC entry point is the
  app's own read-only enumeration command.

## Out of scope

- Anything requiring the vendor Windows client, vendor installers, or firmware
  images; those are not part of this repository.
- Kernels or distributions that do not ship WebKitGTK 4.1 / the documented
  runtime dependencies.
