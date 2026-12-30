// SPDX-License-Identifier: GPL-3.0-or-later

//! Linux `hidraw` byte channel used by the read-only GLW probe.
//!
//! [`enumerate_devices`](crate::enumerate_devices) never opens a device node;
//! this module is the single place in the workspace that opens `/dev/hidraw*`
//! for input/output, and it only accepts a node the caller already picked
//! through [`crate::select_glw_config_node`].
//!
//! The node is opened non-blocking so a sleeping keyboard cannot hang the
//! caller longer than the requested timeout. Only `std` file APIs and the
//! `libc::O_NONBLOCK` constant are used; there is no `unsafe` code.
//!
//! The channel knows nothing about GLW frames — it moves one 64-byte report at
//! a time. The command whitelist (`0x04`/`0x05`) is enforced above it by
//! `mchose-protocol` and the `mchose-core` adapter.

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// Length of one GLW report on Linux `hidraw`.
///
/// Kept in sync with `mchose_protocol::frame::REPORT_LEN` by a compile-time
/// assertion in `mchose-core`.
pub const HIDRAW_REPORT_LEN: usize = 64;

/// Longest report accepted from the kernel: one report plus an optional leading
/// report-ID byte that the kernel adds for devices with numbered reports.
const READ_BUFFER_LEN: usize = HIDRAW_REPORT_LEN + 1;

/// How often a non-blocking read is retried while waiting for a report.
const POLL_INTERVAL: Duration = Duration::from_millis(1);

/// Why a byte channel could not be opened.
#[derive(Debug)]
pub enum OpenError {
    /// The path is not a `/dev/hidrawN` node, so nothing was opened.
    NotAHidrawNode { path: PathBuf },
    /// The kernel refused or the node disappeared.
    Io(io::Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAHidrawNode { path } => write!(
                f,
                "refusing to open {}: only /dev/hidraw<N> nodes may be opened",
                path.display()
            ),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotAHidrawNode { .. } => None,
            Self::Io(error) => Some(error),
        }
    }
}

impl From<OpenError> for io::Error {
    fn from(error: OpenError) -> Self {
        match error {
            OpenError::Io(error) => error,
            OpenError::NotAHidrawNode { path } => io::Error::new(
                ErrorKind::InvalidInput,
                format!(
                    "refusing to open {}: only /dev/hidraw<N> nodes may be opened",
                    path.display()
                ),
            ),
        }
    }
}

/// A `/dev/hidrawN` node opened for one 64-byte report at a time.
#[derive(Debug)]
pub struct HidrawChannel {
    path: PathBuf,
    file: File,
}

impl HidrawChannel {
    /// Open a hidraw node read/write without blocking.
    ///
    /// Rejects anything that is not `/dev/hidraw<digits>` before touching the
    /// file system, so a mistyped path can never open an unrelated device.
    pub fn open(path: &Path) -> Result<Self, OpenError> {
        if !is_hidraw_node_path(path) {
            return Err(OpenError::NotAHidrawNode {
                path: path.to_path_buf(),
            });
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .map_err(OpenError::Io)?;
        Ok(Self {
            path: path.to_path_buf(),
            file,
        })
    }

    /// The node path this channel was opened on.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Send one report, retrying while the kernel buffer is momentarily full.
    ///
    /// `hidraw` writes are report-atomic: the kernel accepts the whole report
    /// or none of it, so a retry can never duplicate bytes.
    pub fn write_report(
        &mut self,
        report: &[u8; HIDRAW_REPORT_LEN],
        timeout: Duration,
    ) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.file.write_all(report) {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(io::Error::new(
                            ErrorKind::TimedOut,
                            "hidraw node did not accept the report in time",
                        ));
                    }
                    thread::sleep(POLL_INTERVAL);
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Read one report, or `Ok(None)` when none arrived within `timeout`.
    ///
    /// Reports of an unexpected length are ignored and the wait continues:
    /// the node may carry unrelated input traffic that is not a GLW frame.
    pub fn read_report(
        &mut self,
        timeout: Duration,
    ) -> io::Result<Option<[u8; HIDRAW_REPORT_LEN]>> {
        let deadline = Instant::now() + timeout;
        let mut buffer = [0u8; READ_BUFFER_LEN];
        loop {
            match self.file.read(&mut buffer) {
                Ok(0) => {}
                Ok(count) => {
                    if let Some(report) = take_report(&buffer[..count]) {
                        return Ok(Some(report));
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                Err(error) => return Err(error),
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            thread::sleep(POLL_INTERVAL);
        }
    }
}

/// Turn the bytes the kernel returned into one report.
///
/// Devices without numbered reports deliver exactly 64 bytes; devices with
/// report ID `0` deliver one leading `0x00` byte. Anything else is not a GLW
/// report and is dropped by the caller.
fn take_report(bytes: &[u8]) -> Option<[u8; HIDRAW_REPORT_LEN]> {
    let payload = match bytes.len() {
        HIDRAW_REPORT_LEN => bytes,
        // `REPORT_LEN + 1` with a leading report ID byte.
        len if len == HIDRAW_REPORT_LEN + 1 && bytes[0] == 0x00 => &bytes[1..],
        _ => return None,
    };
    let mut report = [0u8; HIDRAW_REPORT_LEN];
    report.copy_from_slice(payload);
    Some(report)
}

/// Whether `path` names a `/dev/hidrawN` node.
///
/// The check is purely lexical: it runs before any file system access so a
/// wrong path can never be opened by accident.
pub fn is_hidraw_node_path(path: &Path) -> bool {
    if path.parent() != Some(Path::new("/dev")) {
        return false;
    }
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let Some(index) = name.strip_prefix("hidraw") else {
        return false;
    };
    !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_dev_hidraw_nodes() {
        assert!(is_hidraw_node_path(Path::new("/dev/hidraw0")));
        assert!(is_hidraw_node_path(Path::new("/dev/hidraw12")));

        assert!(!is_hidraw_node_path(Path::new("/dev/hidraw")));
        assert!(!is_hidraw_node_path(Path::new("/dev/hidrawX")));
        assert!(!is_hidraw_node_path(Path::new("/dev/hidraw1/extra")));
        assert!(!is_hidraw_node_path(Path::new("/tmp/hidraw1")));
        assert!(!is_hidraw_node_path(Path::new("hidraw1")));
        assert!(!is_hidraw_node_path(Path::new("/dev/sda")));
        assert!(!is_hidraw_node_path(Path::new("/dev/ttyUSB0")));
    }

    #[test]
    fn refuses_to_open_anything_but_a_hidraw_node() {
        // `/dev/null` exists but must never be opened by this channel.
        let result = HidrawChannel::open(Path::new("/dev/null"));
        assert!(matches!(result, Err(OpenError::NotAHidrawNode { .. })));
        let error: io::Error = result.expect_err("refused").into();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn takes_a_plain_report() {
        let mut bytes = [0u8; HIDRAW_REPORT_LEN];
        bytes[0] = 0xaa;
        bytes[HIDRAW_REPORT_LEN - 1] = 0x10;
        let report = take_report(&bytes).expect("report");
        assert_eq!(report, bytes);
    }

    #[test]
    fn takes_a_report_with_a_leading_zero_report_id() {
        let mut bytes = [0u8; HIDRAW_REPORT_LEN + 1];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = index as u8;
        }
        bytes[0] = 0x00;
        let report = take_report(&bytes).expect("report");
        assert_eq!(report[0], 0x01);
        assert_eq!(report[HIDRAW_REPORT_LEN - 1], HIDRAW_REPORT_LEN as u8);
    }

    #[test]
    fn drops_reports_of_any_other_shape() {
        assert!(take_report(&[]).is_none());
        assert!(take_report(&[0u8; 8]).is_none());
        assert!(take_report(&[0u8; HIDRAW_REPORT_LEN - 1]).is_none());
        let mut numbered = [0u8; HIDRAW_REPORT_LEN + 1];
        numbered[0] = 0x01;
        assert!(take_report(&numbered).is_none(), "report ID 1 is not GLW");
    }
}
