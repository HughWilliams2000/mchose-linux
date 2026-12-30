// SPDX-License-Identifier: GPL-3.0-or-later

use mchose_core::{enumerate_devices, HidrawDevice, APP_NAME, APP_VERSION};
use mchose_protocol::mock::MockGlwDevice;
use mchose_protocol::replay::{self, LogFile};
use std::collections::BTreeMap;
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
            "GLW 配置集合（usage 0001:0000）位于 {}；`mchose probe` 只打开该节点并只发送 0x04/0x05 读命令。",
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
    let mut device_arg: Option<&str> = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--mock" => mock = true,
            "--json" => json = true,
            "--device" => match iter.next() {
                Some(value) => device_arg = Some(value),
                None => {
                    eprintln!("--device 需要一个 /dev/hidrawN 路径");
                    return ExitCode::from(2);
                }
            },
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

    if mock && device_arg.is_some() {
        eprintln!("--mock 与 --device 不能同时使用。");
        return ExitCode::from(2);
    }

    if mock {
        return probe_mock(json);
    }
    probe_real(device_arg, json)
}

fn probe_mock(json: bool) -> ExitCode {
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
        return print_json(&payload);
    }

    println!("{APP_NAME} {APP_VERSION} — probe（模拟设备，未访问任何真实 HID 设备）");
    print_probe_blocks(&report);
    println!("写入的报文数: {}", device.written_reports());
    println!();
    println!("说明: 以上全部为合成夹具数据，仅用于验证帧编解码与 block 读取流程。");

    ExitCode::SUCCESS
}

fn probe_real(device_arg: Option<&str>, json: bool) -> ExitCode {
    let devices = match enumerate_devices() {
        Ok(devices) => devices,
        Err(error) => {
            eprintln!("failed to enumerate /sys/class/hidraw: {error}");
            return ExitCode::from(1);
        }
    };

    // Only the MCHOSE `0001:0000` collection may be probed. `--device` narrows
    // the list, it never widens it.
    let target = match device_arg {
        Some(path) => {
            let wanted = std::path::Path::new(path);
            let found = devices.iter().find(|device| device.dev_path == wanted);
            if found.is_none() {
                eprintln!(
                    "指定的 {path} 不在当前 hidraw 枚举结果中；未打开任何 /dev/hidraw* 节点。"
                );
                return ExitCode::from(2);
            }
            found
        }
        None => mchose_core::select_glw_config_node(&devices),
    };
    let Some(target) = target else {
        eprintln!(
            "没有找到 MCHOSE 的 GLW 配置集合（usage 0001:0000）；未打开任何 /dev/hidraw* 节点。"
        );
        return ExitCode::from(1);
    };
    if !target.is_glw_candidate() {
        eprintln!(
            "{} 不是 MCHOSE 的 GLW 配置集合（usage {}）；只允许探测 0001:0000 节点，未打开该节点。",
            target.dev_path.display(),
            format_usage(target)
        );
        return ExitCode::from(2);
    }

    let report = match mchose_core::probe_hidraw(
        &target.dev_path,
        mchose_core::probe::DEFAULT_TIMEOUT,
    ) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("probe failed: {error}");
            if let mchose_core::ProbeError::Open { source, .. } = &error {
                if source.kind() == std::io::ErrorKind::PermissionDenied {
                    eprintln!(
                        "提示: 该节点没有写权限。请确认 udev/70-mchose.rules 已安装且已重新插拔设备，"
                    );
                    eprintln!(
                        "      并且当前用户会话拥有 uaccess ACL（getfacl {} 应显示 user:<you>:rw-）。",
                        target.dev_path.display()
                    );
                }
            }
            return ExitCode::from(1);
        }
    };

    if json {
        let payload = serde_json::json!({
            "mock": false,
            "device": {
                "hidraw": target.hidraw,
                "dev_path": target.dev_path,
                "vendor_id": target.vendor_id,
                "product_id": target.product_id,
                "name": target.name,
            },
            "report": report,
        });
        return print_json(&payload);
    }

    println!("{APP_NAME} {APP_VERSION} — probe（真机只读：仅发送 GLW 读命令 0x04/0x05）");
    println!(
        "设备: {} {}  {:04x}:{:04x}  {}",
        target.hidraw,
        target.dev_path.display(),
        target.vendor_id,
        target.product_id,
        target.name.as_deref().unwrap_or("(no HID_NAME)")
    );
    print_probe_blocks(&report);
    println!();
    println!("说明: 本次只向该节点发送 0x04/0x05 读命令并读取回复；没有发送任何写入、");
    println!("      恢复出厂或固件命令，也没有打开键盘/鼠标/厂商页集合。");

    ExitCode::SUCCESS
}

fn print_probe_blocks(report: &mchose_core::ProbeReport) {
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
}

fn print_json(payload: &serde_json::Value) -> ExitCode {
    match serde_json::to_string_pretty(payload) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("failed to encode JSON: {error}");
            ExitCode::from(1)
        }
    }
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
    let replies = replay::replies(&log);
    let reply_groups = replay::reply_groups(&replies);
    let unverified_replies = replies
        .iter()
        .filter(|reply| !reply.checksum_verified())
        .count();
    let blocks = replay::blocks(&exchanges);
    let battery = blocks
        .profile
        .as_ref()
        .and_then(|block| mchose_protocol::glw::parse_battery(block));
    let diagnosis = replay::diagnose(&log);

    if json {
        let payload = serde_json::json!({
            "schema": log.schema,
            "exchanges": exchanges.len(),
            "paired": paired,
            "replies": replies.len(),
            "unverified_replies": unverified_replies,
            "reply_commands": reply_groups
                .iter()
                .map(|group| serde_json::json!({
                    "command": group.command,
                    "frames": group.frames,
                    "offsets": group.offsets,
                }))
                .collect::<Vec<_>>(),
            "base_block": blocks.base.map(|block| block.to_vec()),
            "profile_block": blocks.profile.map(|block| block.to_vec()),
            "battery": battery,
            "diagnosis": {
                "requests": diagnosis.requests,
                "inputs": diagnosis.inputs,
                "device_attached": diagnosis.device_attached,
                "open_rejections": diagnosis.open_rejections,
                "tx_rejections": diagnosis.tx_rejections,
            },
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
    println!("设备回复总览: {} 帧（按命令分组，含未配对）", replies.len());
    if unverified_replies > 0 {
        println!(
            "  其中 {} 帧校验和不符合 0x04/0x05 规则（官方页面只比对 magic/命令/长度/偏移，不校验回复校验和）",
            unverified_replies
        );
    }
    for group in &reply_groups {
        let offsets = group
            .offsets
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let known = if mchose_protocol::glw::is_read_only_command(group.command) {
            "已确认的只读命令"
        } else {
            "未确认：仅观察记录，项目不会发送"
        };
        println!(
            "  cmd=0x{:02x}  {:>3} 帧  off=[{}]  {}",
            group.command, group.frames, offsets, known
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
    if replies.is_empty() {
        println!("无回复诊断（仅根据日志本身，不访问设备）:");
        println!(
            "  请求 {} 帧，原始输入报告 {} 帧",
            diagnosis.requests, diagnosis.inputs
        );
        if !diagnosis.device_attached {
            println!("  logger 从未挂上 inputreport 监听（日志里没有 device:attached）");
            println!("  可能原因：设备是在粘贴 logger 之后才授权的，旧版 logger 不会观察它的回复");
            println!("  处理：用当前 tools/webhid-logger.js 重新粘贴并重跑，再保存这份日志");
        }
        for line in rejection_lines(&diagnosis.open_rejections) {
            println!("  open() 被拒绝 {line}");
        }
        for line in rejection_lines(&diagnosis.tx_rejections) {
            println!("  report 调用被拒绝 {line}");
        }
    }
    println!();
    println!("注意: 原始日志包含设备序列号，只能保存在本地，不要提交到 Git。");

    ExitCode::SUCCESS
}

/// Collapse identical rejection messages into one `×N: message` line each.
fn rejection_lines(messages: &[String]) -> Vec<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for message in messages {
        *counts.entry(message.as_str()).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(message, count)| format!("×{count}: {message}"))
        .collect()
}

fn print_help() {
    println!("{APP_NAME} {APP_VERSION}");
    println!();
    println!("用法:");
    println!("  mchose list [--json] [--full]");
    println!("                             列出 Linux hidraw 节点（只读）");
    println!("  mchose probe [--device /dev/hidrawN] [--json]");
    println!("                             真机只读探测：只发送 GLW 读命令 0x04/0x05");
    println!("  mchose probe --mock [--json]");
    println!("                             用模拟设备验证 GLW 只读探测流程");
    println!("  mchose replay <log.json> [--json]");
    println!("                             离线回放 tools/webhid-logger.js 的本地日志");
    println!("  mchose version             显示版本");
    println!("  mchose help                显示帮助");
    println!();
    println!("默认隐藏设备序列号（HID_UNIQ）；仅在确认安全时使用 --full 显示原始序列号。");
    println!("list 只读取 sysfs，不打开 /dev/hidraw*；probe 只打开 MCHOSE 的 GLW 配置集合");
    println!("（usage 0001:0000），且只发送已确认的读命令 0x04/0x05（帧格式于 2026-12-29");
    println!("用真机 WebHID 抓包确认，8 字节帧头）。键盘、鼠标与 FF31/FF70 厂商集合不会被打开。");
    println!("本项目不提供任何写入、恢复出厂或固件升级命令。");
}
