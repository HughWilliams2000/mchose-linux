// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only enumeration of Linux `hidraw` devices.
//!
//! This module never opens `/dev/hidraw*`. It only reads Linux sysfs
//! metadata, so it cannot accidentally change device configuration.

use serde::Serialize;
use std::fs;
use std::io;
use std::path::PathBuf;

/// USB vendor ID used by MCHOSE device families.
pub const MCHOSE_VENDOR_ID: u16 = 0x3837;

/// K99 V3 wired keyboard.
pub const K99_V3_USB_PRODUCT_ID: u16 = 0x2020;

/// K99 V3 2.4 GHz receiver. Other MCHOSE keyboards share this PID.
pub const K99_V3_WIRELESS_PRODUCT_ID: u16 = 0x3033;

const HIDRAW_SYSFS: &str = "/sys/class/hidraw";

/// Placeholder that replaces a device serial (`HID_UNIQ`) in default output.
pub const REDACTED_UNIQ: &str = "<redacted>";

/// Information about one Linux hidraw node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HidrawDevice {
    /// Kernel name such as `hidraw4`.
    pub hidraw: String,
    /// Device node path such as `/dev/hidraw4`.
    pub dev_path: PathBuf,
    /// HID bus number from `HID_ID`.
    pub bus: u16,
    /// USB/HID vendor ID.
    pub vendor_id: u16,
    /// USB/HID product ID.
    pub product_id: u16,
    /// `HID_NAME` from sysfs.
    pub name: Option<String>,
    /// `HID_PHYS` from sysfs.
    pub phys: Option<String>,
    /// `HID_UNIQ` from sysfs.
    pub uniq: Option<String>,
    /// Length of the HID report descriptor in bytes, or 0 when unavailable.
    pub report_descriptor_len: usize,
    /// Whether the node reports a MCHOSE vendor ID.
    pub is_mchose: bool,
}

impl HidrawDevice {
    /// Return a copy whose device serial is replaced by [`REDACTED_UNIQ`].
    ///
    /// `HID_UNIQ` is normally the device serial number, a stable identifier
    /// that links a keyboard to a person. Default tool output hides it so that
    /// copied logs and bug reports do not leak it; callers that really need
    /// the raw value must opt in explicitly.
    pub fn redacted(&self) -> Self {
        let mut device = self.clone();
        device.uniq = match device.uniq.as_deref() {
            Some(value) if !value.is_empty() => Some(REDACTED_UNIQ.to_owned()),
            _ => None,
        };
        device
    }
}

/// Enumerate hidraw nodes with device serials hidden.
///
/// This is the default entry point for CLI and desktop UI output. The raw
/// inventory stays available through [`enumerate_devices`] for diagnostics
/// that the user explicitly requested.
pub fn enumerate_public_devices() -> io::Result<Vec<HidrawDevice>> {
    let devices = enumerate_devices()?;
    Ok(devices.iter().map(HidrawDevice::redacted).collect())
}

/// Enumerate all Linux hidraw nodes without opening any device node.
pub fn enumerate_devices() -> io::Result<Vec<HidrawDevice>> {
    let mut devices = Vec::new();

    for entry in fs::read_dir(HIDRAW_SYSFS)?.flatten() {
        let name = entry.file_name();
        let Some(hidraw_name) = name.to_str() else {
            continue;
        };
        if !hidraw_name.starts_with("hidraw") {
            continue;
        }

        let device_dir = entry.path().join("device");
        let uevent = match fs::read_to_string(device_dir.join("uevent")) {
            Ok(value) => value,
            Err(_) => continue,
        };

        let parsed = parse_uevent(&uevent);
        let id = parsed.hid_id.unwrap_or(HidId {
            bus: 0,
            vendor_id: 0,
            product_id: 0,
        });
        let report_descriptor_len = fs::metadata(device_dir.join("report_descriptor"))
            .map(|metadata| metadata.len() as usize)
            .unwrap_or(0);

        devices.push(HidrawDevice {
            hidraw: hidraw_name.to_owned(),
            dev_path: PathBuf::from("/dev").join(hidraw_name),
            bus: id.bus,
            vendor_id: id.vendor_id,
            product_id: id.product_id,
            name: parsed.name,
            phys: parsed.phys,
            uniq: parsed.uniq,
            report_descriptor_len,
            is_mchose: id.vendor_id == MCHOSE_VENDOR_ID,
        });
    }

    devices.sort_by(|left, right| {
        hidraw_index(&left.hidraw)
            .cmp(&hidraw_index(&right.hidraw))
            .then_with(|| left.hidraw.cmp(&right.hidraw))
    });

    Ok(devices)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HidId {
    bus: u16,
    vendor_id: u16,
    product_id: u16,
}

struct ParsedUevent {
    hid_id: Option<HidId>,
    name: Option<String>,
    phys: Option<String>,
    uniq: Option<String>,
}

fn parse_uevent(contents: &str) -> ParsedUevent {
    let mut parsed = ParsedUevent {
        hid_id: None,
        name: None,
        phys: None,
        uniq: None,
    };

    for line in contents.lines() {
        if let Some(value) = line.strip_prefix("HID_ID=") {
            parsed.hid_id = parse_hid_id(value);
        } else if let Some(value) = line.strip_prefix("HID_NAME=") {
            parsed.name = Some(value.to_owned());
        } else if let Some(value) = line.strip_prefix("HID_PHYS=") {
            parsed.phys = Some(value.to_owned());
        } else if let Some(value) = line.strip_prefix("HID_UNIQ=") {
            parsed.uniq = Some(value.to_owned());
        }
    }

    parsed
}

fn parse_hid_id(value: &str) -> Option<HidId> {
    let mut parts = value.split(':');
    let bus = parse_hex_u16(parts.next()?)?;
    let vendor_id = parse_hex_u16(parts.next()?)?;
    let product_id = parse_hex_u16(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }

    Some(HidId {
        bus,
        vendor_id,
        product_id,
    })
}

fn parse_hex_u16(value: &str) -> Option<u16> {
    u16::try_from(u32::from_str_radix(value, 16).ok()?).ok()
}

fn hidraw_index(name: &str) -> u32 {
    name.strip_prefix("hidraw")
        .and_then(|index| index.parse::<u32>().ok())
        .unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kernel_hid_id() {
        assert_eq!(
            parse_hid_id("0003:00003837:00002020"),
            Some(HidId {
                bus: 3,
                vendor_id: 0x3837,
                product_id: 0x2020,
            })
        );
    }

    #[test]
    fn rejects_malformed_hid_ids() {
        assert_eq!(parse_hid_id(""), None);
        assert_eq!(parse_hid_id("0003:3837"), None);
        assert_eq!(parse_hid_id("0003:3837:2020:extra"), None);
        assert_eq!(parse_hid_id("0003:not-hex:2020"), None);
        assert_eq!(parse_hid_id("0003:10000:2020"), None);
    }

    #[test]
    fn parses_uevent_fields() {
        let parsed = parse_uevent(
            "DRIVER=hid-generic\n\
             HID_ID=0003:00003837:00003033\n\
             HID_NAME=MCHOSE K99 V3 2.4G\n\
             HID_PHYS=usb-0000:00:14.0-4/input1\n\
             HID_UNIQ=serial\n",
        );

        assert_eq!(
            parsed.hid_id,
            Some(HidId {
                bus: 3,
                vendor_id: 0x3837,
                product_id: 0x3033,
            })
        );
        assert_eq!(parsed.name.as_deref(), Some("MCHOSE K99 V3 2.4G"));
        assert_eq!(parsed.phys.as_deref(), Some("usb-0000:00:14.0-4/input1"));
        assert_eq!(parsed.uniq.as_deref(), Some("serial"));
    }

    #[test]
    fn sorts_hidraw_names_numerically() {
        let mut names = vec!["hidraw10", "hidraw2", "hidraw1"];
        names.sort_by_key(|name| hidraw_index(name));
        assert_eq!(names, vec!["hidraw1", "hidraw2", "hidraw10"]);
    }

    fn sample_device(uniq: Option<&str>) -> HidrawDevice {
        HidrawDevice {
            hidraw: "hidraw4".to_owned(),
            dev_path: PathBuf::from("/dev/hidraw4"),
            bus: 3,
            vendor_id: 0x3837,
            product_id: 0x3033,
            name: Some("MCHOSE K99 V3 2.4G".to_owned()),
            phys: Some("usb-0000:00:14.0-4/input1".to_owned()),
            uniq: uniq.map(str::to_owned),
            report_descriptor_len: 123,
            is_mchose: true,
        }
    }

    /// Synthetic `HID_UNIQ` for the redaction tests. Everything in this file is
    /// public, so it must never be a real device serial.
    const SYNTHETIC_SERIAL: &str = "0123456789ABCDEF0123456789ABCDEF";

    #[test]
    fn redacts_device_serial() {
        let device = sample_device(Some(SYNTHETIC_SERIAL));
        let redacted = device.redacted();

        assert_eq!(redacted.uniq.as_deref(), Some(REDACTED_UNIQ));
        assert_eq!(redacted.hidraw, device.hidraw);
        assert_eq!(redacted.phys, device.phys);
        assert_eq!(redacted.report_descriptor_len, device.report_descriptor_len);
        assert_eq!(redacted.is_mchose, device.is_mchose);
        // The original value must survive for callers that opt in.
        assert_eq!(device.uniq.as_deref(), Some(SYNTHETIC_SERIAL));
    }

    #[test]
    fn redacted_serial_is_not_serialized() {
        let device = sample_device(Some(SYNTHETIC_SERIAL));
        let json = serde_json::to_string(&device.redacted()).unwrap();

        assert!(json.contains(REDACTED_UNIQ), "{json}");
        assert!(!json.contains(&SYNTHETIC_SERIAL[..16]), "{json}");
    }

    #[test]
    fn redaction_drops_empty_and_missing_serials() {
        assert_eq!(sample_device(None).redacted().uniq, None);
        assert_eq!(sample_device(Some("")).redacted().uniq, None);
    }
}
