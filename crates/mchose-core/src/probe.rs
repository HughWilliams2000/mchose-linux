// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only GLW probe: reads the base block and the active profile block.
//!
//! Only the two read commands `0x04` and `0x05` are ever sent. The module is
//! transport-agnostic: the same code runs against the in-memory
//! [`mchose_protocol::mock::MockGlwDevice`] today and against a real node once
//! the first device capture has confirmed the frame layout.

use mchose_protocol::frame::{Frame, FrameError, MAX_DATA};
use mchose_protocol::glw::{
    parse_battery, BatteryStatus, BLOCK_LEN, CMD_READ_ACTIVE_PROFILE, CMD_READ_BASE_BLOCK,
};
use mchose_protocol::transport::{exchange, ExchangeError, HidTransport};
use serde::Serialize;
use std::time::Duration;

/// Reply timeout used by the CLI. Community notes report sub-100 ms answers on
/// an awake device; anything slower is treated as "asleep" rather than retried.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(1200);

/// Result of a read-only GLW probe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProbeReport {
    /// 64-byte base block (`0x04`). Proves the device speaks GLW.
    pub base_block: Vec<u8>,
    /// 64-byte active profile block (`0x05`).
    pub profile_block: Vec<u8>,
    /// Battery level decoded from the profile block, when the layout holds.
    pub battery: Option<BatteryStatus>,
}

/// Read both blocks and decode the battery level.
pub fn probe<T: HidTransport>(
    transport: &mut T,
    timeout: Duration,
) -> Result<ProbeReport, ExchangeError> {
    let base_block = read_block(transport, CMD_READ_BASE_BLOCK, timeout)?;
    let profile_block = read_block(transport, CMD_READ_ACTIVE_PROFILE, timeout)?;
    let battery = parse_battery(&profile_block);
    Ok(ProbeReport {
        base_block,
        profile_block,
        battery,
    })
}

/// Read a whole 64-byte block in as few chunks as the frame allows.
///
/// A 64-byte block needs two reads: `56` bytes at offset `0`, then `8` bytes
/// at offset `56`. Captures use the same 56/8 split.
fn read_block<T: HidTransport>(
    transport: &mut T,
    command: u8,
    timeout: Duration,
) -> Result<Vec<u8>, ExchangeError> {
    let mut block = vec![0u8; BLOCK_LEN];
    let mut offset = 0usize;
    while offset < BLOCK_LEN {
        let length = (BLOCK_LEN - offset).min(MAX_DATA) as u8;
        let request = Frame::request(command, length, offset as u16)?;
        let reply = exchange(transport, &request, timeout)?;
        let data = reply.data();
        if data.len() != usize::from(length) {
            return Err(ExchangeError::Frame(FrameError::UnexpectedPayloadLength {
                expected: length,
                actual: data.len(),
            }));
        }
        block[offset..offset + data.len()].copy_from_slice(data);
        offset += data.len();
    }
    Ok(block)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mchose_protocol::mock::MockGlwDevice;
    use mchose_protocol::transport::TransportError;

    #[test]
    fn probe_reads_both_blocks_from_the_mock_device() {
        let mut device = MockGlwDevice::new();
        device.set_battery(87, true);
        let report = probe(&mut device, DEFAULT_TIMEOUT).expect("probe");

        assert_eq!(report.base_block.len(), BLOCK_LEN);
        assert_eq!(report.profile_block.len(), BLOCK_LEN);
        assert_eq!(report.base_block, device.base_block());
        assert_eq!(report.profile_block, device.profile_block());
        assert_eq!(
            report.battery,
            Some(BatteryStatus {
                percent: 87,
                charging: true
            })
        );
        // Two reads (56 + 8) for each of the two blocks.
        assert_eq!(device.written_reports(), 4);
    }

    #[test]
    fn probe_reports_exact_percentage_not_vendor_rounding() {
        let mut device = MockGlwDevice::new();
        device.set_battery(94, false);
        let report = probe(&mut device, DEFAULT_TIMEOUT).expect("probe");
        let battery = report.battery.expect("battery status");
        assert_eq!(battery.percent, 94, "the vendor UI would show 90");
        assert!(!battery.charging);
    }

    #[test]
    fn probe_times_out_on_a_sleeping_device() {
        let mut device = MockGlwDevice::new();
        device.set_asleep(true);
        let result = probe(&mut device, DEFAULT_TIMEOUT);
        assert!(matches!(
            result,
            Err(ExchangeError::Transport(TransportError::Timeout))
        ));
    }

    #[test]
    fn probe_report_serialises_without_panicking() {
        let mut device = MockGlwDevice::new();
        let report = probe(&mut device, DEFAULT_TIMEOUT).expect("probe");
        let json = serde_json::to_string(&report).expect("json");
        assert!(json.contains("\"percent\":95"), "{json}");
        assert!(json.contains("\"charging\":false"), "{json}");
    }
}
