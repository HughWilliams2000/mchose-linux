// SPDX-License-Identifier: GPL-3.0-or-later

//! Desktop shell for MCHOSE Linux.
//!
//! The web UI is intentionally thin: device discovery and protocol operations
//! live in Rust. Two read-only commands exist today: listing the hidraw
//! inventory (sysfs only) and the GLW read-only probe, which opens the MCHOSE
//! `0001:0000` collection and sends nothing but the two confirmed read
//! commands `0x04`/`0x05`.

use mchose_core::{BatteryStatus, HidrawDevice};
use serde::Serialize;

/// Return the current Linux hidraw inventory without opening any device node.
///
/// The webview only ever receives the redacted inventory: device serials
/// (`HID_UNIQ`) stay in the Rust process and are never rendered or logged.
#[tauri::command]
fn list_hidraw_devices() -> Result<Vec<HidrawDevice>, String> {
    mchose_core::enumerate_public_devices().map_err(|error| error.to_string())
}

/// Result of a read-only GLW probe, as shown on the device page.
#[derive(Debug, Serialize)]
pub struct GlwStatus {
    /// Kernel name such as `hidraw1`.
    pub hidraw: String,
    /// Node path such as `/dev/hidraw1`.
    pub dev_path: String,
    /// `HID_NAME` of the probed device.
    pub name: Option<String>,
    /// Battery level and charging flag decoded from the profile block.
    pub battery: Option<BatteryStatus>,
}

/// Run the read-only GLW probe against the MCHOSE `0001:0000` collection.
///
/// Returns `Ok(None)` when no such collection is present: nothing is opened and
/// nothing is sent. The blocks themselves are not handed to the webview; only
/// the decoded battery status leaves Rust.
#[tauri::command]
async fn probe_glw_device() -> Result<Option<GlwStatus>, String> {
    match tauri::async_runtime::spawn_blocking(probe_glw_blocking).await {
        Ok(result) => result,
        Err(error) => Err(error.to_string()),
    }
}

fn probe_glw_blocking() -> Result<Option<GlwStatus>, String> {
    let devices = mchose_core::enumerate_public_devices().map_err(|error| error.to_string())?;
    let Some(target) = mchose_core::select_glw_config_node(&devices) else {
        return Ok(None);
    };
    let report = mchose_core::probe_hidraw(&target.dev_path, mchose_core::probe::DEFAULT_TIMEOUT)
        .map_err(|error| error.to_string())?;
    Ok(Some(GlwStatus {
        hidraw: target.hidraw.clone(),
        dev_path: target.dev_path.display().to_string(),
        name: target.name.clone(),
        battery: report.battery,
    }))
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            list_hidraw_devices,
            probe_glw_device
        ])
        .run(tauri::generate_context!())
        .expect("error while running MCHOSE Linux");
}
