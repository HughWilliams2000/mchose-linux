// SPDX-License-Identifier: GPL-3.0-or-later

//! GLW frame encoding and decoding.
//!
//! # Layout (B/C-level hypothesis, see crate docs)
//!
//! One report is 64 bytes on Linux `hidraw`. Windows `hidapi` prepends a
//! `0x00` report-ID byte, which is why some community notes describe the same
//! frame as 65 bytes.
//!
//! ```text
//! byte  0     1    2        3    4    5     6     7..63
//!       magic cmd  reserved sum  len  offLo offHi data (57 bytes)
//! ```
//!
//! * `magic` is [`REQUEST_MAGIC`] for host-to-device frames and
//!   [`REPLY_MAGIC`] for device-to-host frames;
//! * `len` is the number of block bytes the device returns starting at the
//!   little-endian `offset`;
//! * `sum` is the low byte of the running total over `len`, `offLo`, `offHi`
//!   and the whole 57-byte data area (zero padding included). The community
//!   request `55 03 00 38 38 00 00 00` matches this rule for `len = 0x38` and
//!   an all-zero payload, which is why the length byte is part of the sum.

use std::fmt;

/// Length of one HID report on Linux `hidraw`.
pub const REPORT_LEN: usize = 64;

/// Bytes in front of the data area: magic, command, reserved, checksum,
/// length, offset low/high.
pub const HEADER_LEN: usize = 7;

/// Capacity of the data area (bytes `7..=63`).
pub const MAX_DATA: usize = REPORT_LEN - HEADER_LEN;

/// Magic byte of a request frame (host to device).
pub const REQUEST_MAGIC: u8 = 0x55;

/// Magic byte of a reply frame (device to host).
pub const REPLY_MAGIC: u8 = 0xAA;

const INDEX_COMMAND: usize = 1;
const INDEX_CHECKSUM: usize = 3;
const INDEX_LENGTH: usize = 4;
const INDEX_OFFSET_LO: usize = 5;
const INDEX_DATA: usize = HEADER_LEN;

/// Why a report could not be turned into a [`Frame`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    /// The report was not exactly [`REPORT_LEN`] bytes long.
    InvalidReportLength { actual: usize },
    /// The first byte was neither [`REQUEST_MAGIC`] nor [`REPLY_MAGIC`].
    UnknownMagic { actual: u8 },
    /// The `len` field asks for more bytes than the data area can carry.
    DataTooLong { length: u8 },
    /// The checksum byte does not match the payload.
    ChecksumMismatch { expected: u8, actual: u8 },
    /// The reply answered a different command than the request asked for.
    UnexpectedCommand { expected: u8, actual: u8 },
    /// A reply was required but a request frame was received (or vice versa).
    UnexpectedDirection { wanted_reply: bool },
    /// The reply carried a different number of bytes than the request asked for.
    UnexpectedPayloadLength { expected: u8, actual: usize },
    /// Caller-supplied data was shorter than the frame's `len` field.
    ShortPayload { length: u8, provided: usize },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidReportLength { actual } => {
                write!(f, "report must be {REPORT_LEN} bytes, got {actual}")
            }
            Self::UnknownMagic { actual } => {
                write!(f, "unknown frame magic 0x{actual:02x}")
            }
            Self::DataTooLong { length } => {
                write!(
                    f,
                    "frame length {length} exceeds the {MAX_DATA}-byte data area"
                )
            }
            Self::ChecksumMismatch { expected, actual } => {
                write!(
                    f,
                    "checksum mismatch: expected 0x{expected:02x}, got 0x{actual:02x}"
                )
            }
            Self::UnexpectedCommand { expected, actual } => {
                write!(
                    f,
                    "reply command 0x{actual:02x} does not match request 0x{expected:02x}"
                )
            }
            Self::UnexpectedDirection { wanted_reply } => {
                if *wanted_reply {
                    write!(
                        f,
                        "expected a reply frame (0x{REPLY_MAGIC:02x}), got a request frame"
                    )
                } else {
                    write!(
                        f,
                        "expected a request frame (0x{REQUEST_MAGIC:02x}), got a reply frame"
                    )
                }
            }
            Self::UnexpectedPayloadLength { expected, actual } => {
                write!(
                    f,
                    "reply carried {actual} bytes, request asked for {expected}"
                )
            }
            Self::ShortPayload { length, provided } => {
                write!(
                    f,
                    "frame length {length} needs {length} data bytes, only {provided} given"
                )
            }
        }
    }
}

impl std::error::Error for FrameError {}

/// One decoded GLW frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    magic: u8,
    command: u8,
    length: u8,
    offset: u16,
    data: [u8; MAX_DATA],
}

impl Frame {
    /// Build a request asking for `length` bytes of `command` at `offset`.
    pub fn request(command: u8, length: u8, offset: u16) -> Result<Self, FrameError> {
        static ZEROS: [u8; MAX_DATA] = [0u8; MAX_DATA];
        Self::new(REQUEST_MAGIC, command, length, offset, &ZEROS)
    }

    /// Build a reply frame. Only the simulator and tests use this.
    pub fn reply(command: u8, length: u8, offset: u16, data: &[u8]) -> Result<Self, FrameError> {
        Self::new(REPLY_MAGIC, command, length, offset, data)
    }

    fn new(
        magic: u8,
        command: u8,
        length: u8,
        offset: u16,
        data: &[u8],
    ) -> Result<Self, FrameError> {
        if usize::from(length) > MAX_DATA {
            return Err(FrameError::DataTooLong { length });
        }
        if data.len() < usize::from(length) {
            return Err(FrameError::ShortPayload {
                length,
                provided: data.len(),
            });
        }
        let mut payload = [0u8; MAX_DATA];
        let copied = data.len().min(MAX_DATA);
        payload[..copied].copy_from_slice(&data[..copied]);
        Ok(Self {
            magic,
            command,
            length,
            offset,
            data: payload,
        })
    }

    /// Command byte of this frame.
    pub fn command(&self) -> u8 {
        self.command
    }

    /// Number of payload bytes carried by this frame.
    pub fn length(&self) -> u8 {
        self.length
    }

    /// Block offset the payload was read from.
    pub fn offset(&self) -> u16 {
        self.offset
    }

    /// `true` for device-to-host frames.
    pub fn is_reply(&self) -> bool {
        self.magic == REPLY_MAGIC
    }

    /// The `length` payload bytes of this frame.
    pub fn data(&self) -> &[u8] {
        &self.data[..usize::from(self.length)]
    }

    /// `len + offLo + offHi + data area`, truncated to one byte.
    pub fn checksum(&self) -> u8 {
        let offset = self.offset.to_le_bytes();
        let mut sum = self.length;
        sum = sum.wrapping_add(offset[0]).wrapping_add(offset[1]);
        for byte in &self.data {
            sum = sum.wrapping_add(*byte);
        }
        sum
    }

    /// Serialise the frame into a 64-byte `hidraw` report.
    pub fn encode(&self) -> [u8; REPORT_LEN] {
        let mut report = [0u8; REPORT_LEN];
        report[0] = self.magic;
        report[INDEX_COMMAND] = self.command;
        report[INDEX_CHECKSUM] = self.checksum();
        report[INDEX_LENGTH] = self.length;
        let offset = self.offset.to_le_bytes();
        report[INDEX_OFFSET_LO] = offset[0];
        report[INDEX_OFFSET_LO + 1] = offset[1];
        report[INDEX_DATA..].copy_from_slice(&self.data);
        report
    }

    /// Parse a 64-byte report and verify magic, length and checksum.
    pub fn decode(report: &[u8]) -> Result<Self, FrameError> {
        if report.len() != REPORT_LEN {
            return Err(FrameError::InvalidReportLength {
                actual: report.len(),
            });
        }
        let magic = report[0];
        if magic != REQUEST_MAGIC && magic != REPLY_MAGIC {
            return Err(FrameError::UnknownMagic { actual: magic });
        }
        let length = report[INDEX_LENGTH];
        if usize::from(length) > MAX_DATA {
            return Err(FrameError::DataTooLong { length });
        }
        let mut data = [0u8; MAX_DATA];
        data.copy_from_slice(&report[INDEX_DATA..]);
        let frame = Self {
            magic,
            command: report[INDEX_COMMAND],
            length,
            offset: u16::from_le_bytes([report[INDEX_OFFSET_LO], report[INDEX_OFFSET_LO + 1]]),
            data,
        };
        let expected = frame.checksum();
        let actual = report[INDEX_CHECKSUM];
        if expected != actual {
            return Err(FrameError::ChecksumMismatch { expected, actual });
        }
        Ok(frame)
    }

    /// Parse a report that must be the reply to `command`.
    pub fn decode_reply(report: &[u8], command: u8) -> Result<Self, FrameError> {
        let frame = Self::decode(report)?;
        if !frame.is_reply() {
            return Err(FrameError::UnexpectedDirection { wanted_reply: true });
        }
        if frame.command != command {
            return Err(FrameError::UnexpectedCommand {
                expected: command,
                actual: frame.command,
            });
        }
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_header_matches_documented_layout() {
        let report = Frame::request(0x05, 56, 0).expect("request frame").encode();
        assert_eq!(report.len(), REPORT_LEN);
        assert_eq!(
            &report[..8],
            &[0x55, 0x05, 0x00, 0x38, 0x38, 0x00, 0x00, 0x00],
            "magic, command, reserved, checksum, length, offset, data"
        );
        assert!(report[8..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn request_checksum_covers_length_and_offset() {
        let frame = Frame::request(0x04, 8, 56).expect("request frame");
        assert_eq!(frame.checksum(), 8u8.wrapping_add(56));
        let report = frame.encode();
        assert_eq!(report[3], 64);
        assert_eq!(&report[5..7], &[56, 0], "offset is little-endian");
    }

    #[test]
    fn reply_round_trips_with_payload() {
        let payload: Vec<u8> = (0..56u8).collect();
        let frame = Frame::reply(0x05, 56, 0, &payload).expect("reply frame");
        assert!(frame.is_reply());
        assert_eq!(frame.data(), payload.as_slice());

        let report = frame.encode();
        let decoded = Frame::decode_reply(&report, 0x05).expect("decoded reply");
        assert_eq!(decoded, frame);
        assert_eq!(decoded.data(), payload.as_slice());
    }

    #[test]
    fn second_chunk_keeps_offset() {
        let payload = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let frame = Frame::reply(0x05, 8, 56, &payload).expect("reply frame");
        let decoded = Frame::decode(&frame.encode()).expect("decoded");
        assert_eq!(decoded.offset(), 56);
        assert_eq!(decoded.length(), 8);
        assert_eq!(decoded.data(), &payload);
    }

    #[test]
    fn checksum_truncates_to_one_byte() {
        let payload = [0xFFu8; 56];
        let frame = Frame::reply(0x04, 56, 0, &payload).expect("reply frame");
        assert_eq!(frame.checksum(), (56u32 + 56 * 255) as u8);
    }

    #[test]
    fn decode_rejects_wrong_report_length() {
        let report = Frame::request(0x05, 56, 0).expect("request").encode();
        assert_eq!(
            Frame::decode(&report[..63]),
            Err(FrameError::InvalidReportLength { actual: 63 })
        );
        let mut longer = report.to_vec();
        longer.push(0);
        assert_eq!(
            Frame::decode(&longer),
            Err(FrameError::InvalidReportLength { actual: 65 })
        );
    }

    #[test]
    fn decode_rejects_foreign_magic() {
        let mut report = [0u8; REPORT_LEN];
        report[0] = 0x13;
        report[1] = 0x4A;
        assert_eq!(
            Frame::decode(&report),
            Err(FrameError::UnknownMagic { actual: 0x13 })
        );
    }

    #[test]
    fn decode_rejects_length_beyond_data_area() {
        let mut report = Frame::request(0x05, 56, 0).expect("request").encode();
        report[INDEX_LENGTH] = (MAX_DATA + 1) as u8;
        assert_eq!(
            Frame::decode(&report),
            Err(FrameError::DataTooLong {
                length: (MAX_DATA + 1) as u8
            })
        );
    }

    #[test]
    fn decode_rejects_corrupted_checksum() {
        let mut report = Frame::reply(0x05, 4, 0, &[1, 2, 3, 4])
            .expect("reply")
            .encode();
        let original = report[INDEX_CHECKSUM];
        report[INDEX_CHECKSUM] = original.wrapping_add(1);
        assert_eq!(
            Frame::decode(&report),
            Err(FrameError::ChecksumMismatch {
                expected: original,
                actual: original.wrapping_add(1)
            })
        );
        report[INDEX_CHECKSUM] = original;
        report[10] ^= 0xFF;
        assert!(matches!(
            Frame::decode(&report),
            Err(FrameError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn decode_reply_rejects_request_frames() {
        let report = Frame::request(0x05, 56, 0).expect("request").encode();
        assert_eq!(
            Frame::decode_reply(&report, 0x05),
            Err(FrameError::UnexpectedDirection { wanted_reply: true })
        );
    }

    #[test]
    fn decode_reply_rejects_other_command() {
        let report = Frame::reply(0x04, 4, 0, &[9, 9, 9, 9])
            .expect("reply")
            .encode();
        assert_eq!(
            Frame::decode_reply(&report, 0x05),
            Err(FrameError::UnexpectedCommand {
                expected: 0x05,
                actual: 0x04
            })
        );
    }

    #[test]
    fn builders_reject_oversized_or_short_payloads() {
        assert_eq!(
            Frame::request(0x05, (MAX_DATA + 1) as u8, 0),
            Err(FrameError::DataTooLong {
                length: (MAX_DATA + 1) as u8
            })
        );
        assert_eq!(
            Frame::reply(0x05, 8, 0, &[0; 4]),
            Err(FrameError::ShortPayload {
                length: 8,
                provided: 4
            })
        );
    }
}
