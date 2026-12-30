// SPDX-License-Identifier: GPL-3.0-or-later

//! Real `hidraw` transport for the read-only GLW probe.
//!
//! [`HidrawTransport`] is the only adapter that turns 64-byte GLW frames into
//! `hidraw` I/O. It can only be constructed for a `/dev/hidrawN` node, and it
//! re-checks the read-only command whitelist on its own: even a caller that
//! bypasses [`mchose_protocol::transport::exchange`] cannot push a write,
//! reset, firmware or OTA command through it.

use mchose_hid::channel::{HidrawChannel, OpenError, HIDRAW_REPORT_LEN};
use mchose_protocol::frame::{Frame, REPORT_LEN};
use mchose_protocol::glw::is_read_only_command;
use mchose_protocol::transport::{HidTransport, TransportError};
use std::io;
use std::path::Path;
use std::time::Duration;

/// The frame layer and the byte channel must agree on the report size.
const _: () = assert!(HIDRAW_REPORT_LEN == REPORT_LEN);

/// Time a single `hidraw` write may wait for kernel buffer space. The writes go
/// to an interrupt endpoint and are answered in milliseconds on an awake device.
pub const WRITE_TIMEOUT: Duration = Duration::from_millis(200);

/// A `/dev/hidrawN` node carrying GLW frames.
#[derive(Debug)]
pub struct HidrawTransport {
    channel: HidrawChannel,
}

impl HidrawTransport {
    /// Open the GLW config node.
    ///
    /// `path` must be the `/dev/hidrawN` node of the MCHOSE `0001:0000`
    /// collection; anything else is rejected by [`HidrawChannel::open`].
    pub fn open(path: &Path) -> Result<Self, OpenError> {
        Ok(Self {
            channel: HidrawChannel::open(path)?,
        })
    }

    /// The node this transport writes to.
    pub fn path(&self) -> &Path {
        self.channel.path()
    }
}

impl HidTransport for HidrawTransport {
    fn write_report(&mut self, report: &[u8; REPORT_LEN]) -> Result<(), TransportError> {
        check_outgoing_report(report)?;
        self.channel
            .write_report(report, WRITE_TIMEOUT)
            .map_err(TransportError::Io)
    }

    fn read_report(&mut self, timeout: Duration) -> Result<[u8; REPORT_LEN], TransportError> {
        match self
            .channel
            .read_report(timeout)
            .map_err(TransportError::Io)?
        {
            Some(report) => Ok(report),
            None => Err(TransportError::Timeout),
        }
    }
}

/// Refuse anything that is not a request frame for a read-only command.
///
/// This is the second layer of the whitelist: `exchange` already refuses such
/// requests before writing, and this guard makes the transport safe on its own.
fn check_outgoing_report(report: &[u8; REPORT_LEN]) -> Result<(), TransportError> {
    let frame = Frame::decode(report).map_err(|error| {
        TransportError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("refusing to send an invalid GLW report: {error}"),
        ))
    })?;
    if frame.is_reply() {
        return Err(refused("refusing to send a device reply frame"));
    }
    if !is_read_only_command(frame.command()) {
        return Err(refused(&format!(
            "refusing to send command 0x{:02x}: only the read-only GLW commands 0x04/0x05 may be sent",
            frame.command()
        )));
    }
    Ok(())
}

fn refused(message: &str) -> TransportError {
    TransportError::Io(io::Error::new(
        io::ErrorKind::PermissionDenied,
        message.to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mchose_protocol::glw::{CMD_READ_ACTIVE_PROFILE, CMD_READ_BASE_BLOCK};

    #[test]
    fn allows_the_two_read_commands() {
        for command in [CMD_READ_BASE_BLOCK, CMD_READ_ACTIVE_PROFILE] {
            let report = Frame::request(command, 56, 0).expect("request").encode();
            assert!(check_outgoing_report(&report).is_ok());
        }
    }

    #[test]
    fn refuses_write_shaped_commands() {
        for command in [0x03, 0x06, 0x0a, 0xa9, 0xf1, 0xf2] {
            let report = Frame::request(command, 56, 0).expect("request").encode();
            let error = check_outgoing_report(&report).expect_err("refused");
            match error {
                TransportError::Io(error) => {
                    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
                }
                other => panic!("unexpected error: {other}"),
            }
        }
    }

    #[test]
    fn refuses_reply_frames_and_corrupt_reports() {
        let reply = Frame::reply(CMD_READ_BASE_BLOCK, 8, 0, &[0u8; 8])
            .expect("reply")
            .encode();
        assert!(check_outgoing_report(&reply).is_err());

        let mut corrupt = Frame::request(CMD_READ_BASE_BLOCK, 56, 0)
            .expect("request")
            .encode();
        corrupt[3] ^= 0xff;
        assert!(check_outgoing_report(&corrupt).is_err());

        assert!(check_outgoing_report(&[0u8; REPORT_LEN]).is_err());
    }

    #[test]
    fn refuses_to_open_anything_but_a_hidraw_node() {
        assert!(HidrawTransport::open(Path::new("/dev/null")).is_err());
    }
}
