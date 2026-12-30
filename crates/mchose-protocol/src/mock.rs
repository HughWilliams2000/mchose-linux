// SPDX-License-Identifier: GPL-3.0-or-later

//! In-memory GLW device for tests and `mchose probe --mock`.
//!
//! Everything this device returns is synthetic. It never opens
//! `/dev/hidraw*`, and it only answers the two read commands.

use crate::frame::{Frame, MAX_DATA, REPORT_LEN};
use crate::glw::{
    BATTERY_OFFSET, BLOCK_LEN, CHARGING_BIT, CMD_READ_ACTIVE_PROFILE, CMD_READ_BASE_BLOCK,
    CONSTANT_100_OFFSET,
};
use crate::transport::{HidTransport, TransportError};
use std::time::Duration;

/// Marker at the start of the synthetic base block, so any log makes it
/// obvious that no real device was contacted.
pub const MOCK_BASE_MARKER: &[u8] = b"MCHOSE-LINUX-MOCK";

/// A simulated K99 V3 that speaks the GLW read commands.
#[derive(Debug, Clone)]
pub struct MockGlwDevice {
    base_block: [u8; BLOCK_LEN],
    profile_block: [u8; BLOCK_LEN],
    pending: Option<[u8; REPORT_LEN]>,
    asleep: bool,
    written_reports: usize,
}

impl Default for MockGlwDevice {
    fn default() -> Self {
        Self::new()
    }
}

impl MockGlwDevice {
    /// Create a device that answers with the synthetic blocks.
    pub fn new() -> Self {
        let mut base_block = [0u8; BLOCK_LEN];
        base_block[..MOCK_BASE_MARKER.len()].copy_from_slice(MOCK_BASE_MARKER);
        let mut device = Self {
            base_block,
            profile_block: [0u8; BLOCK_LEN],
            pending: None,
            asleep: false,
            written_reports: 0,
        };
        device.set_battery(95, false);
        device
    }

    /// Store a battery level in the synthetic profile block.
    ///
    /// Values above `100` are clamped, mirroring a device that never reports
    /// more than a full battery.
    pub fn set_battery(&mut self, percent: u8, charging: bool) {
        let charging_bit = if charging { CHARGING_BIT } else { 0x00 };
        self.profile_block[BATTERY_OFFSET] = percent.min(100) | charging_bit;
        // Keep the well-known constant byte so a decoder that reads offset 10
        // instead of offset 32 would visibly report 100.
        self.profile_block[CONSTANT_100_OFFSET] = 0x64;
    }

    /// Build a device from two complete blocks, e.g. reassembled from a
    /// capture by [`crate::replay`].
    pub fn from_blocks(base_block: [u8; BLOCK_LEN], profile_block: [u8; BLOCK_LEN]) -> Self {
        Self {
            base_block,
            profile_block,
            pending: None,
            asleep: false,
            written_reports: 0,
        }
    }

    /// Simulate a sleeping keyboard: writes are accepted but never answered.
    pub fn set_asleep(&mut self, asleep: bool) {
        self.asleep = asleep;
    }

    /// Number of reports written to this device so far.
    pub fn written_reports(&self) -> usize {
        self.written_reports
    }

    /// The synthetic base block.
    pub fn base_block(&self) -> &[u8] {
        &self.base_block
    }

    /// The synthetic active profile block.
    pub fn profile_block(&self) -> &[u8] {
        &self.profile_block
    }

    fn reply_to(&mut self, request: &Frame) {
        let block = match request.command() {
            CMD_READ_BASE_BLOCK => &self.base_block,
            CMD_READ_ACTIVE_PROFILE => &self.profile_block,
            // Unknown commands (and therefore every write-shaped command) stay
            // silent, exactly like a device that does not implement them.
            _ => return,
        };
        let start = usize::from(request.offset());
        let end = start + usize::from(request.length());
        if end > BLOCK_LEN {
            return;
        }
        let mut data = [0u8; MAX_DATA];
        let length = usize::from(request.length());
        data[..length].copy_from_slice(&block[start..end]);
        if let Ok(reply) =
            Frame::reply(request.command(), request.length(), request.offset(), &data)
        {
            self.pending = Some(reply.encode());
        }
    }
}

impl HidTransport for MockGlwDevice {
    fn write_report(&mut self, report: &[u8; REPORT_LEN]) -> Result<(), TransportError> {
        self.written_reports += 1;
        self.pending = None;
        if self.asleep {
            return Ok(());
        }
        let Ok(request) = Frame::decode(report) else {
            return Ok(());
        };
        if request.is_reply() {
            return Ok(());
        }
        self.reply_to(&request);
        Ok(())
    }

    fn read_report(&mut self, _timeout: Duration) -> Result<[u8; REPORT_LEN], TransportError> {
        self.pending.take().ok_or(TransportError::Timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glw::{parse_battery, BatteryStatus};
    use crate::transport::{exchange, ExchangeError};

    const TIMEOUT: Duration = Duration::from_millis(50);

    #[test]
    fn answers_base_block_reads() {
        let mut device = MockGlwDevice::new();
        let request = Frame::request(CMD_READ_BASE_BLOCK, 56, 0).expect("request");
        let reply = exchange(&mut device, &request, TIMEOUT).expect("reply");
        assert!(reply.is_reply());
        assert_eq!(reply.command(), CMD_READ_BASE_BLOCK);
        assert_eq!(reply.length(), 56);
        assert_eq!(reply.data(), &device.base_block()[..56]);
        assert_eq!(&reply.data()[..MOCK_BASE_MARKER.len()], MOCK_BASE_MARKER);
        assert_eq!(device.written_reports(), 1);
    }

    #[test]
    fn answers_profile_block_second_chunk() {
        let mut device = MockGlwDevice::new();
        device.set_battery(87, true);
        let request = Frame::request(CMD_READ_ACTIVE_PROFILE, 8, 56).expect("request");
        let reply = exchange(&mut device, &request, TIMEOUT).expect("reply");
        assert_eq!(reply.offset(), 56);
        assert_eq!(reply.data(), &device.profile_block()[56..64]);
    }

    #[test]
    fn profile_reply_carries_battery_byte() {
        let mut device = MockGlwDevice::new();
        device.set_battery(62, true);
        let request = Frame::request(CMD_READ_ACTIVE_PROFILE, 56, 0).expect("request");
        let reply = exchange(&mut device, &request, TIMEOUT).expect("reply");
        let block = reply.data();
        assert_eq!(block[BATTERY_OFFSET], 0x80 | 62);
        assert_eq!(
            parse_battery(block),
            Some(BatteryStatus {
                percent: 62,
                charging: true
            })
        );
        assert_eq!(block[CONSTANT_100_OFFSET], 0x64);
    }

    #[test]
    fn refuses_unknown_commands_before_writing() {
        let mut device = MockGlwDevice::new();
        let request = Frame::request(0x02, 8, 0).expect("request");
        let result = exchange(&mut device, &request, TIMEOUT);
        assert!(matches!(
            result,
            Err(ExchangeError::Disallowed { command: 0x02 })
        ));
        assert_eq!(
            device.written_reports(),
            0,
            "a refused command must never reach the device"
        );
    }

    #[test]
    fn stays_silent_for_unknown_commands_written_directly() {
        // Defence in depth: even if a caller bypasses `exchange`, the simulator
        // answers nothing but the two read commands.
        let mut device = MockGlwDevice::new();
        let report = Frame::request(0x02, 8, 0).expect("request").encode();
        assert!(device.write_report(&report).is_ok());
        assert!(matches!(
            device.read_report(Duration::from_millis(1)),
            Err(TransportError::Timeout)
        ));
        assert_eq!(device.written_reports(), 1);
    }

    #[test]
    fn stays_silent_when_asleep() {
        let mut device = MockGlwDevice::new();
        device.set_asleep(true);
        let request = Frame::request(CMD_READ_BASE_BLOCK, 56, 0).expect("request");
        let result = exchange(&mut device, &request, TIMEOUT);
        assert!(matches!(
            result,
            Err(ExchangeError::Transport(TransportError::Timeout))
        ));
    }

    #[test]
    fn ignores_reports_that_are_not_valid_frames() {
        let mut device = MockGlwDevice::new();
        let mut corrupted = Frame::request(CMD_READ_BASE_BLOCK, 56, 0)
            .expect("request")
            .encode();
        corrupted[3] ^= 0xFF;
        assert!(device.write_report(&corrupted).is_ok());
        assert!(matches!(
            device.read_report(Duration::from_millis(1)),
            Err(TransportError::Timeout)
        ));
    }

    #[test]
    fn ignores_reads_past_the_end_of_the_block() {
        let mut device = MockGlwDevice::new();
        let request = Frame::request(CMD_READ_ACTIVE_PROFILE, 16, 56).expect("request");
        let result = exchange(&mut device, &request, TIMEOUT);
        assert!(matches!(
            result,
            Err(ExchangeError::Transport(TransportError::Timeout))
        ));
    }
}
