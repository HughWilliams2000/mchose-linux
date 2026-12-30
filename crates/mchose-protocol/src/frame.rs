// SPDX-License-Identifier: GPL-3.0-or-later

//! GLW frame encoding and decoding.
//!
//! # Layout (A-level evidence, K99 V3 2.4G capture 2026-12-29)
//!
//! One report is 64 bytes on Linux `hidraw` and is sent with report ID `0`.
//! Windows `hidapi` prepends a `0x00` report-ID byte, which is why some
//! community notes describe the same frame as 65 bytes.
//!
//! ```text
//! byte  0     1    2      3    4    5     6     7         8..63
//!       magic cmd  0x00   sum  len  offLo offHi 0x00      data (56 bytes)
//! ```
//!
//! * `magic` is [`REQUEST_MAGIC`] for host-to-device frames and
//!   [`REPLY_MAGIC`] for device-to-host frames;
//! * `len` is the number of block bytes the device returns starting at the
//!   little-endian `offset`;
//! * byte 7 is a reserved byte that was `0x00` in every captured frame of both
//!   directions (4 device replies and 52 vendor page requests);
//! * `sum` is the low byte of the running total over `len`, `offLo`, `offHi`
//!   and the whole 56-byte data area (padding included).
//!
//! ## Why the data area starts at byte 8
//!
//! The first project-local capture of the real device (`tools/webhid-read-probe.js`,
//! 2026-12-29) sent `0x04`/`0x05` with `56 + 8` chunks and got four replies. With
//! the data area at byte 8:
//!
//! * the reassembled profile block reads `config[32] = 0x4b`, i.e. 75 % battery,
//!   matching the community record for offset 32; with a 7-byte header the same
//!   byte lands on `config[31]` and offset 32 reads a bogus `0x00`;
//! * the base block becomes `00 03 00 01 02 03 aa bb` followed by a clean run of
//!   56 `0xa2` padding bytes, and the profile block ends in a clean run of
//!   twelve `0x10` bytes — both runs are broken by a stray `0x00` if byte 7 is
//!   counted as data;
//! * the vendor page's own `0xf2` request carries an ASCII string starting at
//!   byte 8 (`5b 31 37 39 30 39 31 39 ...`, a serial number), never at byte 7.
//!
//! Because byte 7 was always `0x00` in every capture, summing bytes `7..=63`
//! and summing bytes `8..=63` cannot be told apart on real traffic. Decoding
//! therefore accepts a checksum that also covers byte 7, in case a device ever
//! sets it.

use std::fmt;

/// Length of one HID report on Linux `hidraw`.
pub const REPORT_LEN: usize = 64;

/// Bytes in front of the data area: magic, command, `0x00`, checksum, length,
/// offset low/high, reserved. Verified against the real device, see the module
/// docs.
pub const HEADER_LEN: usize = 8;

/// Capacity of the data area (bytes `8..=63`).
pub const MAX_DATA: usize = REPORT_LEN - HEADER_LEN;

/// Magic byte of a request frame (host to device).
pub const REQUEST_MAGIC: u8 = 0x55;

/// Magic byte of a reply frame (device to host).
pub const REPLY_MAGIC: u8 = 0xAA;

const INDEX_COMMAND: usize = 1;
const INDEX_CHECKSUM: usize = 3;
const INDEX_LENGTH: usize = 4;
const INDEX_OFFSET_LO: usize = 5;
/// Reserved byte between the offset and the data area; `0x00` in every capture.
const INDEX_RESERVED: usize = 7;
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
    checksum_ok: bool,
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
            checksum_ok: true,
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

    /// Whether this frame's checksum follows the `0x04`/`0x05` rule.
    ///
    /// [`Frame::decode`] only returns frames for which this is `true`;
    /// [`Frame::decode_unchecked`] reports the real result, so a vendor reply
    /// that does not follow the rule comes back as `false`.
    pub fn checksum_verified(&self) -> bool {
        self.checksum_ok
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
        Self::decode_inner(report, true)
    }

    /// Parse a 64-byte report, checking magic and length but **not** the
    /// checksum.
    ///
    /// The vendor web client matches a reply on magic, command, length
    /// (`<=` the requested length) and offset only — it never recomputes the
    /// reply checksum (`_isMatch` in the GLW driver of the official page). The
    /// K99 V3 uses that freedom: the replies to `0x03` and `0xa9` fail the
    /// checksum rule the `0x04`/`0x05` replies follow, so an offline analysis
    /// of the vendor page needs this entry point. Device traffic stays on
    /// [`Frame::decode`], and [`Frame::checksum_verified`] tells the two apart
    /// afterwards.
    pub fn decode_unchecked(report: &[u8]) -> Result<Self, FrameError> {
        Self::decode_inner(report, false)
    }

    fn decode_inner(report: &[u8], verify_checksum: bool) -> Result<Self, FrameError> {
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
        let mut frame = Self {
            magic,
            command: report[INDEX_COMMAND],
            length,
            offset: u16::from_le_bytes([report[INDEX_OFFSET_LO], report[INDEX_OFFSET_LO + 1]]),
            data,
            checksum_ok: false,
        };
        let expected = frame.checksum();
        let actual = report[INDEX_CHECKSUM];
        let checksum_ok = if expected == actual {
            true
        } else {
            // Byte 7 was `0x00` in every captured frame, so a device that
            // includes it in the sum cannot be told apart from one that does
            // not. Accept that variant instead of rejecting a valid reply.
            let reserved = report[INDEX_RESERVED];
            reserved != 0 && expected.wrapping_add(reserved) == actual
        };
        if verify_checksum && !checksum_ok {
            return Err(FrameError::ChecksumMismatch { expected, actual });
        }
        frame.checksum_ok = checksum_ok;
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
            "magic, command, 0x00, checksum, length, offset, reserved"
        );
        assert!(report[8..].iter().all(|byte| *byte == 0));
    }

    /// The four replies of the 2026-12-29 K99 V3 capture (`tools/webhid-read-probe.js`),
    /// verbatim; long padding runs are written as `<byte>*<count>` to stay readable.
    const CAPTURED_REPLIES: [&str; 4] = [
        "aa 04 00 06 38 00 00 00 00 03 00 01 02 03 aa bb a2*48",
        "aa 04 00 50 08 38 00 00 a2*8 00*48",
        "aa 05 00 ef 38 00 00 00 50 00 aa bb 02 01 00 01 07 3c 03 00 01 00 ff 7c 00 00 00 00 ff 01 01 01 01 64 02 01 01 ff 00 00 4b 00 02 06 00 01 01 00 ff ff ff 00 00 3c 03 01 01 ff 00 00 10 10 10 10",
        "aa 05 00 c0 08 38 00 00 10*8 00*48",
    ];

    fn parse_captured(text: &str) -> [u8; REPORT_LEN] {
        let mut bytes = Vec::new();
        for token in text.split_whitespace() {
            match token.split_once('*') {
                Some((byte, count)) => {
                    let byte = u8::from_str_radix(byte, 16).expect("hex byte");
                    let count: usize = count.parse().expect("run length");
                    bytes.extend(std::iter::repeat_n(byte, count));
                }
                None => bytes.push(u8::from_str_radix(token, 16).expect("hex byte")),
            }
        }
        assert_eq!(
            bytes.len(),
            REPORT_LEN,
            "capture must be exactly one report"
        );
        let mut report = [0u8; REPORT_LEN];
        report.copy_from_slice(&bytes);
        report
    }

    #[test]
    fn decodes_every_reply_of_the_real_device_capture() {
        let mut base = [0u8; 64];
        let mut profile = [0u8; 64];
        for text in CAPTURED_REPLIES {
            let frame = Frame::decode(&parse_captured(text)).expect("captured reply");
            assert!(frame.is_reply());
            let data = frame.data();
            assert_eq!(data.len(), usize::from(frame.length()));
            let start = usize::from(frame.offset());
            let target = match frame.command() {
                0x04 => &mut base,
                0x05 => &mut profile,
                other => panic!("unexpected captured command 0x{other:02x}"),
            };
            target[start..start + data.len()].copy_from_slice(data);
        }

        assert_eq!(
            &base[..8],
            &[0x00, 0x03, 0x00, 0x01, 0x02, 0x03, 0xaa, 0xbb]
        );
        assert!(
            base[8..].iter().all(|byte| *byte == 0xa2),
            "the base block ends in a clean 0xa2 padding run"
        );
        assert_eq!(profile[32], 0x4b, "75 % battery lives at offset 32");
        assert_eq!(
            profile[25], 0x64,
            "the constant 0x64 byte lives at offset 25"
        );
        assert!(
            profile[52..].iter().all(|byte| *byte == 0x10),
            "the profile block ends in a clean 0x10 run"
        );
        let battery = crate::glw::parse_battery(&profile).expect("battery");
        assert_eq!((battery.percent, battery.charging), (75, false));
    }

    /// The K99 V3 answers `0x03` ("device info": firmware versions, build
    /// date, mode string) with 38 payload bytes and a checksum that does not
    /// follow the `0x04`/`0x05` rule. The vendor page accepts it because it
    /// never recomputes a reply checksum, so capture analysis must be able to
    /// read it while `decode` keeps rejecting it. Verbatim from the 2026-12-30
    /// vendor-page capture; it carries no serial number.
    const VENDOR_INFO_REPLY: &str = "aa 03 00 38 26 00 00 00 34 01 31 01 ff ff 2c 53 65 \
        70 20 32 32 20 32 30 32 36 2c 30 39 3a 35 39 3a 34 34 32 2e 34 47 20 44 6f 6e 67 6c 65 \
        00*18";

    #[test]
    fn accepts_the_vendor_info_reply_that_breaks_the_checksum_rule() {
        let report = parse_captured(VENDOR_INFO_REPLY);
        assert!(matches!(
            Frame::decode(&report),
            Err(FrameError::ChecksumMismatch { .. })
        ));

        let frame = Frame::decode_unchecked(&report).expect("vendor reply");
        assert!(frame.is_reply());
        assert!(!frame.checksum_verified());
        assert_eq!(frame.command(), 0x03);
        assert_eq!(frame.length(), 38);
        assert_eq!(frame.offset(), 0);
        assert_eq!(&frame.data()[..2], &[0x34, 0x01], "fw 1.34");
        assert_eq!(&frame.data()[2..4], &[0x31, 0x01], "rf fw 1.31");
    }

    /// A reply may fill the bytes behind `len` with stale data and sum only
    /// the `len` payload bytes — the shape of the captured `0xa9` answer. The
    /// trailing bytes are synthetic here, the captured ones carry a serial.
    #[test]
    fn accepts_a_reply_whose_checksum_covers_only_the_payload() {
        let mut report = [0u8; REPORT_LEN];
        report[0] = REPLY_MAGIC;
        report[1] = 0xA9;
        report[3] = 1u8.wrapping_add(0x75);
        report[4] = 1;
        report[8] = 0x75;
        report[9..16].copy_from_slice(b"nknw919");

        assert!(matches!(
            Frame::decode(&report),
            Err(FrameError::ChecksumMismatch { .. })
        ));
        let frame = Frame::decode_unchecked(&report).expect("vendor reply");
        assert_eq!(frame.command(), 0xA9);
        assert_eq!(frame.length(), 1);
        assert_eq!(frame.data(), &[0x75]);
        assert!(!frame.checksum_verified());
    }

    #[test]
    fn decode_unchecked_still_rejects_foreign_magic_and_long_lengths() {
        let mut report = [0u8; REPORT_LEN];
        report[0] = 0xAA;
        report[4] = (MAX_DATA + 1) as u8;
        assert_eq!(
            Frame::decode_unchecked(&report),
            Err(FrameError::DataTooLong {
                length: (MAX_DATA + 1) as u8
            })
        );

        report[4] = 0;
        report[0] = 0x13;
        assert_eq!(
            Frame::decode_unchecked(&report),
            Err(FrameError::UnknownMagic { actual: 0x13 })
        );
    }

    #[test]
    fn reserved_byte_is_not_part_of_the_data_area() {
        // Reply #4 asks for 8 bytes at offset 56 and carries byte 7 = 0x00.
        // Those eight data bytes must be the 0x10 run, not `00 10 10 ...`.
        let frame = Frame::decode(&parse_captured(CAPTURED_REPLIES[3])).expect("captured reply");
        assert_eq!(frame.offset(), 56);
        assert_eq!(frame.length(), 8);
        assert_eq!(frame.data(), &[0x10; 8]);
    }

    #[test]
    fn accepts_a_checksum_that_covers_the_reserved_byte() {
        let payload = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let mut report = Frame::reply(0x05, 8, 56, &payload).expect("reply").encode();
        let plain_sum = report[INDEX_CHECKSUM];

        // A reserved byte outside the sum is ignored.
        report[INDEX_RESERVED] = 0x11;
        assert_eq!(
            Frame::decode(&report)
                .expect("reserved byte ignored")
                .data(),
            &payload
        );

        // A device that includes the reserved byte in its sum is accepted too.
        report[INDEX_CHECKSUM] = plain_sum.wrapping_add(0x11);
        assert_eq!(
            Frame::decode(&report)
                .expect("reserved-inclusive sum")
                .data(),
            &payload
        );

        // Any other value is still a mismatch.
        report[INDEX_CHECKSUM] = plain_sum.wrapping_add(0x12);
        assert!(matches!(
            Frame::decode(&report),
            Err(FrameError::ChecksumMismatch { .. })
        ));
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
