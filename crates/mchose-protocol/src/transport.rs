// SPDX-License-Identifier: GPL-3.0-or-later

//! Transport abstraction shared by the real hidraw node and the simulator.
//!
//! Nothing here opens a device: the trait only describes how a 64-byte report
//! travels. A real implementation must only be created for a node the user
//! explicitly selected, and it may only carry the read commands defined in
//! [`crate::glw`].

use crate::frame::{Frame, FrameError, REPORT_LEN};
use std::fmt;
use std::io;
use std::time::Duration;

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
    /// Writing or reading the report failed.
    Transport(TransportError),
    /// The report was not a valid reply to the request.
    Frame(FrameError),
}

impl fmt::Display for ExchangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(error) => write!(f, "{error}"),
            Self::Frame(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ExchangeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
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
/// The reply must be a `0xAA` frame for the same command and echo the same
/// `len`; anything else is rejected instead of guessed at.
pub fn exchange<T: HidTransport>(
    transport: &mut T,
    request: &Frame,
    timeout: Duration,
) -> Result<Frame, ExchangeError> {
    transport.write_report(&request.encode())?;
    let report = transport.read_report(timeout)?;
    let reply = Frame::decode_reply(&report, request.command())?;
    if reply.length() != request.length() {
        return Err(ExchangeError::Frame(FrameError::UnexpectedPayloadLength {
            expected: request.length(),
            actual: usize::from(reply.length()),
        }));
    }
    Ok(reply)
}
