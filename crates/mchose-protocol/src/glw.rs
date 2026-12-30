// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only GLW command subset and block layout.
//!
//! The block offsets below were re-checked against the first project-local
//! K99 V3 capture (`tools/webhid-read-probe.js`, 2026-12-29): the profile block
//! answered `0x05` with `config[32] = 0x4b`, i.e. 75 % battery, and the
//! constant `0x64` byte turned up at offset 25.
//!
//! Only the two commands that were observed answering on the keyboard
//! collection `0001:0000` are defined:
//!
//! * [`CMD_READ_BASE_BLOCK`] — reads the device base block;
//! * [`CMD_READ_ACTIVE_PROFILE`] — reads the active profile block, which
//!   carries the battery byte.
//!
//! Any other command value — in particular every write, reset, firmware or
//! OTA command — is deliberately absent. Adding one requires A-level evidence
//! per `docs/02-protocol-capture-plan.md`.
//!
//! The one-shot battery commands of older MCHOSE models (command `0x03` on the
//! bridge project) are not implemented either: they are unverified for the K99
//! V3 and would be an unnecessary write-shaped exchange.

use crate::frame::MAX_DATA;
use serde::{Deserialize, Serialize};

/// Reads the device base block; the main proof that a device speaks GLW.
pub const CMD_READ_BASE_BLOCK: u8 = 0x04;

/// Reads the currently active profile block (battery lives here).
pub const CMD_READ_ACTIVE_PROFILE: u8 = 0x05;

/// Block size of the base and profile blocks.
pub const BLOCK_LEN: usize = 64;

/// Chunk size used by the community captures: `56` then `8` fills one block.
pub const CAPTURE_CHUNK_LEN: u8 = 56;

/// Largest chunk a single reply can carry.
pub const MAX_CHUNK_LEN: u8 = MAX_DATA as u8;

/// Every command this project is allowed to send, in one place.
///
/// Any command outside this list — writes, resets, firmware or OTA commands —
/// must not reach a device before A-level evidence exists; the check lives in
/// [`is_read_only_command`] and is enforced by
/// [`crate::transport::exchange`] and the hidraw adapter.
pub const READ_ONLY_COMMANDS: [u8; 2] = [CMD_READ_BASE_BLOCK, CMD_READ_ACTIVE_PROFILE];

/// Whether `command` is one of the two read-only commands above.
pub fn is_read_only_command(command: u8) -> bool {
    READ_ONLY_COMMANDS.contains(&command)
}

/// Offset of the battery byte inside the active profile block.
pub const BATTERY_OFFSET: usize = 32;

/// Bit 7 of the battery byte: cable plugged in.
pub const CHARGING_BIT: u8 = 0x80;

/// Offset that holds a constant `0x64` in the captured profile block. It is
/// **not** the battery level; it is named here so a decoder cannot mistake it
/// for one.
///
/// The community notes place this byte at offset 10, but the K99 V3 capture of
/// 2026-12-29 shows `0x64` at offset 25 and `0x03` at offset 10.
pub const CONSTANT_100_OFFSET: usize = 25;

/// Battery level and charging flag decoded from the active profile block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryStatus {
    /// Exact percentage the device reports (`0..=100`).
    ///
    /// The vendor client rounds this to 10 % steps (`BATTERY_RANGE_TO_LEVEL`);
    /// MCHOSE Linux shows the exact value instead.
    pub percent: u8,
    /// `true` when [`CHARGING_BIT`] is set, i.e. the cable is plugged in.
    pub charging: bool,
}

/// Decode the battery byte of an active profile block.
///
/// Returns `None` when the block is too short or the masked value is above
/// `100`, which means the layout hypothesis does not hold for this device.
pub fn parse_battery(profile_block: &[u8]) -> Option<BatteryStatus> {
    let raw = *profile_block.get(BATTERY_OFFSET)?;
    let percent = raw & !CHARGING_BIT;
    if percent > 100 {
        return None;
    }
    Some(BatteryStatus {
        percent,
        charging: raw & CHARGING_BIT != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile_with_battery(raw: u8) -> Vec<u8> {
        let mut block = vec![0u8; BLOCK_LEN];
        block[BATTERY_OFFSET] = raw;
        block[CONSTANT_100_OFFSET] = 0x64;
        block
    }

    #[test]
    fn reads_exact_percentage_and_charging_bit() {
        assert_eq!(
            parse_battery(&profile_with_battery(95)),
            Some(BatteryStatus {
                percent: 95,
                charging: false
            })
        );
        assert_eq!(
            parse_battery(&profile_with_battery(0x80 | 92)),
            Some(BatteryStatus {
                percent: 92,
                charging: true
            })
        );
        assert_eq!(
            parse_battery(&profile_with_battery(100)),
            Some(BatteryStatus {
                percent: 100,
                charging: false
            })
        );
    }

    #[test]
    fn ignores_the_constant_0x64_byte() {
        let block = profile_with_battery(41);
        assert_eq!(block[CONSTANT_100_OFFSET], 0x64);
        assert_eq!(parse_battery(&block).map(|status| status.percent), Some(41));
    }

    #[test]
    fn rejects_implausible_blocks() {
        assert_eq!(parse_battery(&[]), None);
        assert_eq!(parse_battery(&[0u8; BATTERY_OFFSET]), None);
        assert_eq!(parse_battery(&profile_with_battery(101)), None);
        assert_eq!(parse_battery(&profile_with_battery(0x80 | 120)), None);
    }

    #[test]
    fn allows_only_the_two_read_commands() {
        assert!(is_read_only_command(CMD_READ_BASE_BLOCK));
        assert!(is_read_only_command(CMD_READ_ACTIVE_PROFILE));
        // Every write-shaped, reset, firmware or vendor-page command is refused.
        for command in [0x00, 0x02, 0x03, 0x06, 0x0a, 0xa9, 0xf1, 0xf2, 0xff] {
            assert!(
                !is_read_only_command(command),
                "command 0x{command:02x} must never be sent"
            );
        }
    }
}
