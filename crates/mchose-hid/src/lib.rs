// SPDX-License-Identifier: GPL-3.0-or-later

//! Linux `hidraw` enumeration and the read-only GLW byte channel.
//!
//! Enumeration ([`enumerate_devices`], [`enumerate_public_devices`]) never
//! opens `/dev/hidraw*`: it only reads Linux sysfs metadata and the sysfs
//! `report_descriptor` attribute, so it cannot accidentally change device
//! configuration.
//!
//! The one place that performs I/O is [`channel`], and it is only used after
//! [`select_glw_config_node`] picked the MCHOSE `0001:0000` collection, with
//! `mchose-protocol` restricting the traffic to the read commands `0x04`/`0x05`.

pub mod channel;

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

/// HID usage page of the vendor control collection that answers GLW frames.
pub const GLW_USAGE_PAGE: u16 = 0x0001;

/// HID usage of the vendor control collection that answers GLW frames.
///
/// The collection is an ordinary keyboard application collection
/// (`0001:0000`) on the K99 V3; the vendor pages `FF31`/`FF70` of the same
/// device do **not** answer GLW frames.
pub const GLW_USAGE: u16 = 0x0000;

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
    /// Usage page of the first application collection, when parseable.
    pub usage_page: Option<u16>,
    /// Usage of the first application collection, when parseable.
    pub usage: Option<u16>,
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

    /// Whether this node is the GLW config collection of a MCHOSE device.
    ///
    /// Only `0001:0000` on a MCHOSE vendor ID answers GLW frames on the K99
    /// V3; the vendor collections `FF31`/`FF70` and the boot keyboard/mouse
    /// collections stay untouched.
    pub fn is_glw_candidate(&self) -> bool {
        self.is_mchose && self.usage_page == Some(GLW_USAGE_PAGE) && self.usage == Some(GLW_USAGE)
    }
}

/// Pick the GLW config collection from an enumerated inventory.
///
/// Returns `None` when no MCHOSE node exposes the `0001:0000` collection,
/// which is the correct answer for unknown MCHOSE devices: nothing is probed
/// speculatively.
pub fn select_glw_config_node(devices: &[HidrawDevice]) -> Option<&HidrawDevice> {
    devices.iter().find(|device| device.is_glw_candidate())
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
        let descriptor = fs::read(device_dir.join("report_descriptor")).unwrap_or_default();
        let report_descriptor_len = descriptor.len();
        let primary = parse_top_level_usages(&descriptor).into_iter().next();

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
            usage_page: primary.map(|(page, _)| page),
            usage: primary.map(|(_, usage)| usage),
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

/// Return the `(usage_page, usage)` pair of every application collection in a
/// HID report descriptor, in descriptor order.
///
/// The parser walks the descriptor item by item and only keeps the top-level
/// application collections; report sizes and counts are irrelevant here.
/// Unknown or truncated items stop the walk instead of guessing, so a junk
/// descriptor yields an empty list rather than wrong collections.
pub fn parse_top_level_usages(descriptor: &[u8]) -> Vec<(u16, u16)> {
    let mut usages = Vec::new();
    let mut usage_page: u16 = 0;
    let mut pending_usage: Option<u32> = None;
    let mut index = 0usize;

    while index < descriptor.len() {
        let prefix = descriptor[index];

        if prefix == 0xFE {
            // Long item: 0xFE, data size, long item tag, data...
            let Some(size) = descriptor.get(index + 1) else {
                break;
            };
            index += 3 + usize::from(*size);
            continue;
        }

        // HID short-item size encoding: 0 -> 0 bytes, 1 -> 1, 2 -> 2, 3 -> 4.
        let size = match prefix & 0x03 {
            0 => 0usize,
            1 => 1,
            2 => 2,
            _ => 4,
        };
        let Some(end) = index.checked_add(1 + size) else {
            break;
        };
        if end > descriptor.len() {
            break;
        }
        let value = read_little_endian(&descriptor[index + 1..end]);
        let kind = (prefix >> 2) & 0x03;
        let tag = (prefix >> 4) & 0x0F;

        match (kind, tag) {
            (1, 0) => usage_page = value as u16,   // Global: Usage Page
            (2, 0) => pending_usage = Some(value), // Local: Usage
            (0, 0x0A) if value == 0x01 => {
                // Main: Collection (Application)
                if let Some(usage) = pending_usage {
                    let (page, id) = if usage > 0xFFFF {
                        // Extended usage: page in the high half word.
                        ((usage >> 16) as u16, (usage & 0xFFFF) as u16)
                    } else {
                        (usage_page, usage as u16)
                    };
                    usages.push((page, id));
                }
            }
            _ => {}
        }

        if kind == 0 {
            // Main items clear the local state.
            pending_usage = None;
        }
        index = end;
    }

    usages
}

fn read_little_endian(bytes: &[u8]) -> u32 {
    let mut value = 0u32;
    for (shift, byte) in bytes.iter().enumerate() {
        value |= u32::from(*byte) << (8 * shift);
    }
    value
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
            usage_page: Some(0x0001),
            usage: Some(0x0006),
            is_mchose: true,
        }
    }

    fn device_with_usage(hidraw: &str, vendor_id: u16, page: u16, usage: u16) -> HidrawDevice {
        HidrawDevice {
            hidraw: hidraw.to_owned(),
            dev_path: PathBuf::from("/dev").join(hidraw),
            bus: 3,
            vendor_id,
            product_id: 0x3033,
            name: Some("MCHOSE K99 V3 2.4G".to_owned()),
            phys: None,
            uniq: None,
            report_descriptor_len: 12,
            usage_page: Some(page),
            usage: Some(usage),
            is_mchose: vendor_id == MCHOSE_VENDOR_ID,
        }
    }

    /// Measured first bytes of the K99 V3 `hidraw1` report descriptor: an
    /// ordinary keyboard application collection `0001:0000`.
    const DESCRIPTOR_CONFIG: &[u8] = &[
        0x05, 0x01, 0x09, 0x00, 0xA1, 0x01, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x19,
    ];

    /// Measured first bytes of `hidraw2`: vendor collection `FF31:0074`.
    const DESCRIPTOR_VENDOR_FF31: &[u8] = &[
        0x06, 0x31, 0xFF, 0x09, 0x74, 0xA1, 0x01, 0x09, 0x75, 0x15, 0x00, 0x26,
    ];

    /// Measured first bytes of `hidraw3`: vendor collection `FF70:0071`.
    const DESCRIPTOR_VENDOR_FF70: &[u8] = &[
        0x06, 0x70, 0xFF, 0x09, 0x71, 0xA1, 0x01, 0x09, 0x62, 0x15, 0x00, 0x26,
    ];

    /// Measured first bytes of `hidraw4`: keyboard collection `0001:0006` that
    /// uses numbered reports.
    const DESCRIPTOR_KEYBOARD_REPORT_IDS: &[u8] = &[
        0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x85, 0x01, 0x05, 0x07, 0x19, 0x00,
    ];

    #[test]
    fn parses_config_collection_usage() {
        assert_eq!(
            parse_top_level_usages(DESCRIPTOR_CONFIG),
            vec![(0x0001, 0x0000)]
        );
    }

    #[test]
    fn parses_vendor_collections() {
        assert_eq!(
            parse_top_level_usages(DESCRIPTOR_VENDOR_FF31),
            vec![(0xFF31, 0x0074)]
        );
        assert_eq!(
            parse_top_level_usages(DESCRIPTOR_VENDOR_FF70),
            vec![(0xFF70, 0x0071)]
        );
    }

    #[test]
    fn parses_keyboard_collection_with_report_ids() {
        assert_eq!(
            parse_top_level_usages(DESCRIPTOR_KEYBOARD_REPORT_IDS),
            vec![(0x0001, 0x0006)]
        );
    }

    #[test]
    fn parses_extended_usage_and_skips_nested_collections() {
        let descriptor = [
            0x0B, 0x00, 0x00, 0x01, 0x00, // Usage (4-byte extended): 0001:0000
            0xA1, 0x01, // Collection (Application)
            0x09, 0x01, // Usage (1)
            0xA1, 0x02, // Collection (Logical) - not an application collection
            0xC0, // End Collection
            0xC0, // End Collection
        ];
        assert_eq!(parse_top_level_usages(&descriptor), vec![(0x0001, 0x0000)]);
    }

    #[test]
    fn stops_on_truncated_or_empty_descriptors() {
        assert_eq!(parse_top_level_usages(&[]), Vec::new());
        assert_eq!(parse_top_level_usages(&[0x05]), Vec::new());
        assert_eq!(parse_top_level_usages(&[0x05, 0x01, 0x09]), Vec::new());
        assert_eq!(parse_top_level_usages(&[0x26, 0xFF]), Vec::new());
        assert_eq!(parse_top_level_usages(&[0xFE]), Vec::new());
    }

    #[test]
    fn selects_only_the_glw_config_collection() {
        let devices = vec![
            device_with_usage("hidraw0", MCHOSE_VENDOR_ID, 0x0001, 0x0006),
            device_with_usage("hidraw1", MCHOSE_VENDOR_ID, 0x0001, 0x0000),
            device_with_usage("hidraw2", MCHOSE_VENDOR_ID, 0xFF31, 0x0074),
            device_with_usage("hidraw3", MCHOSE_VENDOR_ID, 0xFF70, 0x0071),
            device_with_usage("hidraw4", 0x0DB0, 0x0001, 0x0000),
        ];

        let selected = select_glw_config_node(&devices).expect("config node");
        assert_eq!(selected.hidraw, "hidraw1");
        assert!(selected.is_glw_candidate());
        assert!(!devices[2].is_glw_candidate(), "FF31 must stay untouched");
        assert!(!devices[3].is_glw_candidate(), "FF70 must stay untouched");
        assert!(
            !devices[4].is_glw_candidate(),
            "non-MCHOSE vendor must be ignored even with 0001:0000"
        );
    }

    #[test]
    fn selects_nothing_when_no_config_collection_exists() {
        let devices = vec![device_with_usage(
            "hidraw2",
            MCHOSE_VENDOR_ID,
            0xFF31,
            0x0074,
        )];
        assert!(select_glw_config_node(&devices).is_none());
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
