// SPDX-License-Identifier: GPL-3.0-or-later

//! Desktop shell for MCHOSE Linux.
//!
//! The web UI is intentionally thin: device discovery and, later, protocol
//! operations live in Rust. The current command is read-only and only reads
//! sysfs metadata.

use mchose_core::HidrawDevice;

/// Return the current Linux hidraw inventory without opening any device node.
///
/// The webview only ever receives the redacted inventory: device serials
/// (`HID_UNIQ`) stay in the Rust process and are never rendered or logged.
#[tauri::command]
fn list_hidraw_devices() -> Result<Vec<HidrawDevice>, String> {
    mchose_core::enumerate_public_devices().map_err(|error| error.to_string())
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![list_hidraw_devices])
        .run(tauri::generate_context!())
        .expect("error while running MCHOSE Linux");
}
