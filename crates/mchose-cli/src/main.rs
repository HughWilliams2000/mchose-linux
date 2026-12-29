// SPDX-License-Identifier: GPL-3.0-or-later

use mchose_core::{enumerate_devices, HidrawDevice, APP_NAME, APP_VERSION};
use mchose_protocol::mock::MockGlwDevice;
use mchose_protocol::replay::{self, LogFile};
use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    match args.first().map(String::as_str) {
        None | Some("list") => list_devices(&args[1..]),
        Some("probe") => probe_device(&args[1..]),
        Some("replay") => replay_log(&args[1..]),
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
        let tag = if device.is_glw_candidate() {
            " [GLW-CONFIG]"
        } else if device.is_mchose {
            " [MCHOSE]"
        } else {
            ""
        };
        println!(
            "{:<8} {:<15} {:04x}:{:04x}  {:<30} desc={:<4} usage={} {}",
            device.hidraw,
            device.dev_path.display(),
            device.vendor_id,
            device.product_id,
            name,
            device.report_descriptor_len,
            format_usage(device),
            tag
        );
    }
    println!();
    println!(
        "共 {} 个 hidraw 节点，其中 {} 个来自 MCHOSE。",
        devices.len(),
        mchose_count
    );
    if let Some(config) = mchose_core::select_glw_config_node(&devices) {
        println!(
            "GLW 配置集合（usage 0001:0000）位于 {}，本轮只做识别，不打开该节点。",
            config.dev_path.display()
        );
    }

    ExitCode::SUCCESS
}

fn format_usage(device: &HidrawDevice) -> String {
    match (device.usage_page, device.usage) {
        (Some(page), Some(usage)) => format!("{page:04x}:{usage:04x}"),
        _ => "-".to_owned(),
    }
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn probe_device(args: &[String]) -> ExitCode {
    let mut mock = false;
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--mock" => mock = true,
            "--json" => json = true,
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

    if !mock {
        eprintln!("probe 目前只支持 --mock（模拟设备）。");
        eprintln!(
            "帧格式已用真机 WebHID 抓包确认（0x04/0x05，2026-12-29），hidraw 只读路径尚未实现；"
        );
        eprintln!("在这之前本命令不会打开 /dev/hidraw*，也不会向任何真实设备写入数据。");
        return ExitCode::from(2);
    }

    let mut device = MockGlwDevice::new();
    let report = match mchose_core::probe::probe(&mut device, mchose_core::probe::DEFAULT_TIMEOUT) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("probe failed: {error}");
            return ExitCode::from(1);
        }
    };

    if json {
        let payload = serde_json::json!({
            "mock": true,
            "report": report,
            "reports_written": device.written_reports(),
        });
        match serde_json::to_string_pretty(&payload) {
            Ok(output) => println!("{output}"),
            Err(error) => {
                eprintln!("failed to encode JSON: {error}");
                return ExitCode::from(1);
            }
        }
        return ExitCode::SUCCESS;
    }

    println!("{APP_NAME} {APP_VERSION} — probe（模拟设备，未访问任何真实 HID 设备）");
    println!(
        "base block    : {} 字节：{}",
        report.base_block.len(),
        hex_bytes(&report.base_block)
    );
    println!(
        "profile block : {} 字节：{}",
        report.profile_block.len(),
        hex_bytes(&report.profile_block)
    );
    match report.battery {
        Some(battery) => {
            let state = if battery.charging {
                "充电中"
            } else {
                "未充电"
            };
            println!("电量（设备精确值）: {}%（{state}）", battery.percent);
        }
        None => println!("电量: 无法解析（block 布局与实测布局不符）"),
    }
    println!("写入的报文数: {}", device.written_reports());
    println!();
    println!("说明: 以上全部为合成夹具数据，仅用于验证帧编解码与 block 读取流程；");
    println!("      真机只读探测尚未开启（帧格式已于 2026-12-29 用真机确认，hidraw 路径待实现）。");

    ExitCode::SUCCESS
}

fn replay_log(args: &[String]) -> ExitCode {
    let mut path: Option<&str> = None;
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            "--help" | "-h" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            other if other.starts_with('-') => {
                eprintln!("unknown argument: {other}");
                print_help();
                return ExitCode::from(2);
            }
            other => path = Some(other),
        }
    }

    let Some(path) = path else {
        eprintln!("用法: mchose replay <webhid-log.json> [--json]");
        eprintln!("回放 tools/webhid-logger.js 保存的本地日志，不访问任何设备。");
        return ExitCode::from(2);
    };

    let contents = match std::fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) => {
            eprintln!("无法读取 {path}: {error}");
            return ExitCode::from(1);
        }
    };

    let log: LogFile = match serde_json::from_str(&contents) {
        Ok(log) => log,
        Err(error) => {
            eprintln!("无法解析日志 JSON: {error}");
            return ExitCode::from(1);
        }
    };

    let exchanges = replay::exchanges(&log);
    let paired = exchanges
        .iter()
        .filter(|exchange| exchange.reply.is_some())
        .count();
    let blocks = replay::blocks(&exchanges);
    let battery = blocks
        .profile
        .as_ref()
        .and_then(|block| mchose_protocol::glw::parse_battery(block));

    if json {
        let payload = serde_json::json!({
            "schema": log.schema,
            "exchanges": exchanges.len(),
            "paired": paired,
            "base_block": blocks.base.map(|block| block.to_vec()),
            "profile_block": blocks.profile.map(|block| block.to_vec()),
            "battery": battery,
        });
        match serde_json::to_string_pretty(&payload) {
            Ok(output) => println!("{output}"),
            Err(error) => {
                eprintln!("failed to encode JSON: {error}");
                return ExitCode::from(1);
            }
        }
        return ExitCode::SUCCESS;
    }

    println!("{APP_NAME} {APP_VERSION} — WebHID 日志回放（离线，不访问设备）");
    println!("日志 schema: {}", log.schema);
    println!("GLW 请求: {} 帧，其中 {} 帧有回复", exchanges.len(), paired);
    for exchange in &exchanges {
        let request = exchange.request;
        let state = match exchange.reply {
            Some(reply) => format!("回复 {} 字节 @{}", reply.length(), reply.offset()),
            None => "无回复".to_owned(),
        };
        println!(
            "  cmd=0x{:02x} off={:<4} len={:<3} {}",
            request.command(),
            request.offset(),
            request.length(),
            state
        );
    }
    match &blocks.base {
        Some(block) => println!("base block   : 已重组 {} 字节", block.len()),
        None => println!("base block   : 未完整捕获"),
    }
    match &blocks.profile {
        Some(block) => println!("profile block: 已重组 {} 字节", block.len()),
        None => println!("profile block: 未完整捕获"),
    }
    match battery {
        Some(battery) => {
            let state = if battery.charging {
                "充电中"
            } else {
                "未充电"
            };
            println!("电量（设备精确值）: {}%（{state}）", battery.percent);
        }
        None => println!("电量: 无法解析（profile block 未捕获完整或布局与实测布局不符）"),
    }
    println!();
    println!("注意: 原始日志包含设备序列号，只能保存在本地，不要提交到 Git。");

    ExitCode::SUCCESS
}

fn print_help() {
    println!("{APP_NAME} {APP_VERSION}");
    println!();
    println!("用法:");
    println!("  mchose list [--json] [--full]");
    println!("                             列出 Linux hidraw 节点（只读）");
    println!("  mchose probe --mock [--json]");
    println!("                             用模拟设备验证 GLW 只读探测流程");
    println!("  mchose replay <log.json> [--json]");
    println!("                             离线回放 tools/webhid-logger.js 的本地日志");
    println!("  mchose version             显示版本");
    println!("  mchose help                显示帮助");
    println!();
    println!("默认隐藏设备序列号（HID_UNIQ）；仅在确认安全时使用 --full 显示原始序列号。");
    println!("list 只读取 sysfs，不打开 /dev/hidraw*；probe 目前只支持 --mock，");
    println!(
        "帧格式已于 2026-12-29 用真机 WebHID 抓包确认（8 字节帧头）；真机 hidraw 只读路径待实现。"
    );
    println!("本项目不提供任何写入、恢复出厂或固件升级命令。");
}
