// SPDX-License-Identifier: GPL-3.0-or-later

//! Transport abstraction shared by the real hidraw node and the simulator.
//!
//! Nothing here opens a device: the trait only describes how a 64-byte report
//! travels. A real implementation must only be created for a node the user
//! explicitly selected, and it may only carry the read commands defined in
//! [`crate::glw`].

use crate::frame::{Frame, FrameError, REPORT_LEN};
use crate::glw::is_read_only_command;
use std::fmt;
use std::io;
use std::time::{Duration, Instant};

/// A 64-byte report transport.
pub trait HidTransport {
    /// Send one report to the device.
    fn write_report(&mut self, report: &[u8; REPORT_LEN]) -> Result<(), TransportError>;

    /// Read one report. Returns [`TransportError::Timeout`] when the device
    /// stays silent for `timeout`.
    fn read_report(&mut self, timeout: Duration) -> Result<[u8; REPORT_LEN], TransportError>;
}

/// Why a report could not be written or read.
#[derive(Debug)]
pub enum TransportError {
    /// No report arrived within the timeout. A sleeping keyboard does this.
    Timeout,
    /// Operating-system error from the underlying device node.
    Io(io::Error),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => write!(f, "device did not answer within the timeout"),
            Self::Io(error) => write!(f, "transport error: {error}"),
        }
    }
}

impl std::error::Error for TransportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Timeout => None,
            Self::Io(error) => Some(error),
        }
    }
}

/// Why a request/response exchange failed.
#[derive(Debug)]
pub enum ExchangeError {
    /// The request was not a read-only GLW command (or was a reply frame), so
    /// nothing was sent. See [`crate::glw::is_read_only_command`].
    Disallowed { command: u8 },
    /// Writing or reading the report failed.
    Transport(TransportError),
    /// The report was not a valid reply to the request.
    Frame(FrameError),
}

impl fmt::Display for ExchangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disallowed { command } => write!(
                f,
                "refusing to send command 0x{command:02x}: only the read-only GLW commands 0x04/0x05 may be sent"
            ),
            Self::Transport(error) => write!(f, "{error}"),
            Self::Frame(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ExchangeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Disallowed { .. } => None,
            Self::Transport(error) => Some(error),
            Self::Frame(error) => Some(error),
        }
    }
}

impl From<TransportError> for ExchangeError {
    fn from(error: TransportError) -> Self {
        Self::Transport(error)
    }
}

impl From<FrameError> for ExchangeError {
    fn from(error: FrameError) -> Self {
        Self::Frame(error)
    }
}

/// Write `request` and read back the matching reply.
///
/// Enforces the read-only command whitelist: anything that is not one of the
/// two read commands in [`crate::glw`] is refused before a single byte reaches
/// the transport.
///
/// The reply must be a `0xAA` frame for the same command and echo the same
/// `len`; anything else is rejected instead of guessed at. A real `hidraw`
/// node can deliver unrelated input reports (keyboard traffic, late answers to
/// older requests), so a report that is not a reply frame or answers another
/// command is skipped and the wait continues until `timeout`.
pub fn exchange<T: HidTransport>(
    transport: &mut T,
    request: &Frame,
    timeout: Duration,
) -> Result<Frame, ExchangeError> {
    if request.is_reply() || !is_read_only_command(request.command()) {
        return Err(ExchangeError::Disallowed {
            command: request.command(),
        });
    }

    transport.write_report(&request.encode())?;

    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(TransportError::Timeout.into());
        }
        let report = transport.read_report(remaining)?;
        match Frame::decode_reply(&report, request.command()) {
            Ok(reply) => {
                if reply.length() != request.length() {
                    return Err(ExchangeError::Frame(FrameError::UnexpectedPayloadLength {
                        expected: request.length(),
                        actual: usize::from(reply.length()),
                    }));
                }
                return Ok(reply);
            }
            // Not our answer: keep waiting for the frame that is.
            Err(
                FrameError::UnknownMagic { .. }
                | FrameError::UnexpectedDirection { .. }
                | FrameError::UnexpectedCommand { .. },
            ) => continue,
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::REPLY_MAGIC;
    use crate::glw::CMD_READ_BASE_BLOCK;
    use std::collections::VecDeque;

    /// A transport that hands out pre-canned reports and records what was
    /// written, so the exchange loop can be tested without a device.
    struct ScriptedTransport {
        replies: VecDeque<[u8; REPORT_LEN]>,
        written: Vec<[u8; REPORT_LEN]>,
    }

    impl ScriptedTransport {
        fn new(replies: Vec<[u8; REPORT_LEN]>) -> Self {
            Self {
                replies: replies.into(),
                written: Vec::new(),
            }
        }
    }

    impl HidTransport for ScriptedTransport {
        fn write_report(&mut self, report: &[u8; REPORT_LEN]) -> Result<(), TransportError> {
            self.written.push(*report);
            Ok(())
        }

        fn read_report(&mut self, _timeout: Duration) -> Result<[u8; REPORT_LEN], TransportError> {
            self.replies.pop_front().ok_or(TransportError::Timeout)
        }
    }

    const TIMEOUT: Duration = Duration::from_millis(50);

    /// A report that is not a GLW frame at all, e.g. ordinary keyboard input.
    fn noise_report() -> [u8; REPORT_LEN] {
        let mut report = [0u8; REPORT_LEN];
        report[0] = 0x01;
        report
    }

    #[test]
    fn refuses_write_shaped_commands_without_writing() {
        let mut transport = ScriptedTransport::new(Vec::new());
        for command in [0x03, 0x06, 0xa9, 0xf1, 0xf2] {
            let request = Frame::request(command, 56, 0).expect("request");
            assert!(matches!(
                exchange(&mut transport, &request, TIMEOUT),
                Err(ExchangeError::Disallowed { command: actual }) if actual == command
            ));
        }
        assert!(transport.written.is_empty(), "nothing may be sent");
    }

    #[test]
    fn refuses_to_send_reply_frames() {
        let mut transport = ScriptedTransport::new(Vec::new());
        let frame = Frame::reply(CMD_READ_BASE_BLOCK, 8, 0, &[0u8; 8]).expect("reply");
        assert!(matches!(
            exchange(&mut transport, &frame, TIMEOUT),
            Err(ExchangeError::Disallowed { .. })
        ));
        assert!(transport.written.is_empty());
    }

    #[test]
    fn skips_unrelated_input_reports_until_the_reply_arrives() {
        let payload = [7u8; 8];
        let reply = Frame::reply(CMD_READ_BASE_BLOCK, 8, 0, &payload)
            .expect("reply")
            .encode();
        let other_command = Frame::reply(0x05, 8, 0, &payload).expect("reply").encode();
        assert_eq!(other_command[0], REPLY_MAGIC);

        let mut transport = ScriptedTransport::new(vec![noise_report(), other_command, reply]);
        let request = Frame::request(CMD_READ_BASE_BLOCK, 8, 0).expect("request");
        let answer = exchange(&mut transport, &request, TIMEOUT).expect("reply");
        assert_eq!(answer.data(), &payload);
        assert_eq!(transport.written.len(), 1);
        assert_eq!(transport.written[0], request.encode());
    }

    #[test]
    fn times_out_when_the_device_delivers_only_noise() {
        let mut transport = ScriptedTransport::new(vec![noise_report(); 3]);
        let request = Frame::request(CMD_READ_BASE_BLOCK, 8, 0).expect("request");
        let result = exchange(&mut transport, &request, TIMEOUT);
        assert!(matches!(
            result,
            Err(ExchangeError::Transport(TransportError::Timeout))
        ));
    }

    #[test]
    fn rejects_a_reply_of_the_wrong_length() {
        let reply = Frame::reply(CMD_READ_BASE_BLOCK, 16, 0, &[0u8; 16])
            .expect("reply")
            .encode();
        let mut transport = ScriptedTransport::new(vec![reply]);
        let request = Frame::request(CMD_READ_BASE_BLOCK, 8, 0).expect("request");
        assert!(matches!(
            exchange(&mut transport, &request, TIMEOUT),
            Err(ExchangeError::Frame(FrameError::UnexpectedPayloadLength {
                expected: 8,
                actual: 16
            }))
        ));
    }
}
