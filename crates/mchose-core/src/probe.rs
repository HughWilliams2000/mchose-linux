// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only GLW probe: reads the base block and the active profile block.
//!
//! Only the two read commands `0x04` and `0x05` are ever sent. The probe is
//! transport-agnostic: the same code runs against the in-memory
//! [`mchose_protocol::mock::MockGlwDevice`] (`mchose probe --mock`) and against
//! a real `/dev/hidrawN` node through
//! [`crate::transport::HidrawTransport`] (`mchose probe`, and the desktop UI).

use crate::transport::HidrawTransport;
use mchose_protocol::frame::{Frame, FrameError, MAX_DATA};
use mchose_protocol::glw::{
    parse_battery, BatteryStatus, BLOCK_LEN, CMD_READ_ACTIVE_PROFILE, CMD_READ_BASE_BLOCK,
};
use mchose_protocol::transport::{exchange, ExchangeError, HidTransport};
use serde::Serialize;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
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

/// Why a real-device probe could not run.
#[derive(Debug)]
pub enum ProbeError {
    /// The hidraw node could not be opened (missing permission, gone, wrong path).
    Open { path: PathBuf, source: io::Error },
    /// The device was opened but did not answer with valid read replies.
    Exchange(ExchangeError),
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open { path, source } => {
                write!(f, "cannot open {}: {source}", path.display())
            }
            Self::Exchange(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ProbeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Open { source, .. } => Some(source),
            Self::Exchange(error) => Some(error),
        }
    }
}

/// Open the GLW config node and run the read-only probe against it.
///
/// The caller is responsible for picking the node with
/// [`mchose_hid::select_glw_config_node`] (MCHOSE vendor ID + `0001:0000`
/// collection); the transport itself refuses any report that is not one of the
/// two read commands.
pub fn probe_hidraw(dev_path: &Path, timeout: Duration) -> Result<ProbeReport, ProbeError> {
    let mut transport = HidrawTransport::open(dev_path).map_err(|error| ProbeError::Open {
        path: dev_path.to_path_buf(),
        source: error.into(),
    })?;
    probe(&mut transport, timeout).map_err(ProbeError::Exchange)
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
    fn probe_hidraw_refuses_paths_that_are_not_hidraw_nodes() {
        let error = probe_hidraw(Path::new("/dev/null"), DEFAULT_TIMEOUT).expect_err("refused");
        assert!(matches!(error, ProbeError::Open { .. }));
        let error = probe_hidraw(Path::new("/dev/hidraw-not-real"), DEFAULT_TIMEOUT);
        assert!(matches!(error, Err(ProbeError::Open { .. })));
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
