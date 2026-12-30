// SPDX-License-Identifier: GPL-3.0-or-later

//! Application-level services shared by the CLI and the desktop UI.
//!
//! Protocol-specific device families will live behind dedicated modules. For
//! now this crate exposes the safe, read-only device inventory that both
//! frontends can use, plus the read-only GLW probe in [`probe`] and the
//! `hidraw` frame transport in [`transport`].

pub mod probe;
pub mod transport;

pub use mchose_hid::{
    enumerate_devices, enumerate_public_devices, select_glw_config_node, HidrawDevice,
    MCHOSE_VENDOR_ID, REDACTED_UNIQ,
};
pub use mchose_protocol::glw::{BatteryStatus, BLOCK_LEN as PROFILE_BLOCK_LEN};
pub use probe::{probe_hidraw, ProbeError, ProbeReport};
pub use transport::HidrawTransport;

/// Human-facing application name.
pub const APP_NAME: &str = "MCHOSE Linux";

/// Current crate version, sourced from the workspace version.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
