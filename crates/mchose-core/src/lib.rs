// SPDX-License-Identifier: GPL-3.0-or-later

//! Application-level services shared by the CLI and the desktop UI.
//!
//! Protocol-specific device families will live behind dedicated modules. For
//! now this crate exposes the safe, read-only device inventory that both
//! frontends can use while protocol support is being built.

pub use mchose_hid::{
    enumerate_devices, enumerate_public_devices, HidrawDevice, MCHOSE_VENDOR_ID, REDACTED_UNIQ,
};

/// Human-facing application name.
pub const APP_NAME: &str = "MCHOSE Linux";

/// Current crate version, sourced from the workspace version.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
