// SPDX-License-Identifier: GPL-3.0-or-later

use mchose_core::{enumerate_devices, HidrawDevice, APP_NAME, APP_VERSION};
use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    match args.first().map(String::as_str) {
        None | Some("list") => list_devices(&args[1..]),
        Some("version") | Some("--version") | Some("-V") => {
            println!("{APP_NAME} {APP_VERSION}");
            ExitCode::SUCCESS
        }
        Some("help") | Some("--help") | Some("-h") => {
            print_help();
            ExitCode::SUCCESS
        }
        Some(unknown) => {
            eprintln!("unknown command: {unknown}");
            print_help();
            ExitCode::from(2)
        }
    }
}

fn list_devices(args: &[String]) -> ExitCode {
    let mut json = false;
    let mut full = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            "--full" => full = true,
            "--help" | "-h" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument: {other}");
                print_help();
                return ExitCode::from(2);
            }
        }
    }

    let devices = match enumerate_devices() {
        Ok(devices) => devices,
        Err(error) => {
            eprintln!("failed to enumerate /sys/class/hidraw: {error}");
            return ExitCode::from(1);
        }
    };

    if json {
        // Device serials (`HID_UNIQ`) are hidden unless the caller explicitly
        // asked for the raw inventory with `--full`.
        let payload: Vec<_> = if full {
            devices
        } else {
            devices.iter().map(HidrawDevice::redacted).collect()
        };
        match serde_json::to_string_pretty(&payload) {
            Ok(output) => println!("{output}"),
            Err(error) => {
                eprintln!("failed to encode JSON: {error}");
                return ExitCode::from(1);
            }
        }
        return ExitCode::SUCCESS;
    }

    println!("{APP_NAME} {APP_VERSION} — 只读设备枚举");
    if devices.is_empty() {
        println!("没有发现 hidraw 设备。");
        return ExitCode::SUCCESS;
    }

    let mchose_count = devices.iter().filter(|device| device.is_mchose).count();
    for device in &devices {
        let name = device.name.as_deref().unwrap_or("(no HID_NAME)");
        let tag = if device.is_mchose { " [MCHOSE]" } else { "" };
        println!(
            "{:<8} {:<18} {:04x}:{:04x}  {:<34} descriptor={} B{}",
            device.hidraw,
            device.dev_path.display(),
            device.vendor_id,
            device.product_id,
            name,
            device.report_descriptor_len,
            tag
        );
    }
    println!();
    println!(
        "共 {} 个 hidraw 节点，其中 {} 个来自 MCHOSE。",
        devices.len(),
        mchose_count
    );

    ExitCode::SUCCESS
}

fn print_help() {
    println!("{APP_NAME} {APP_VERSION}");
    println!();
    println!("用法:");
    println!("  mchose list [--json] [--full]");
    println!("                             列出 Linux hidraw 节点（只读）");
    println!("  mchose version             显示版本");
    println!("  mchose help                显示帮助");
    println!();
    println!("默认隐藏设备序列号（HID_UNIQ）；仅在确认安全时使用 --full 显示原始序列号。");
    println!("该命令不会打开 /dev/hidraw*，也不会发送任何 HID 报文。");
}
