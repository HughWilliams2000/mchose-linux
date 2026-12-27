# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/) 和 SemVer 的基本约定。

## [Unreleased]

### Added

- MCHOSE Linux 项目骨架、项目规划、技术调研基线、Linux WebHID 取证指南和发布文档；
- Tauri 2 桌面壳与静态 Web UI 骨架；
- `mchose list [--json]`：只读枚举 Linux hidraw 节点；
- udev `uaccess` 规则、安装脚本、CI 与 Linux 打包工作流；
- `tools/webhid-logger.js`、`tools/usbmon-capture.sh` 和 `tools/check-env.sh`。
- GitHub 仓库元数据、VSCode 任务、Cline 规则和开发者交接文档；
- 首版优先级调整为 Debian 13 x86_64 `.deb`，并确认不提供预编译 Arch `.pkg.tar.zst`。

### Security

- 当前不提供任何设备写入命令、固件升级或恢复出厂功能。
- 不接管标准键盘、鼠标或 Consumer Control 接口。

## [0.1.0] - 2026-12-27

初始开发骨架。

### Added

- 首个 draft 发布：仅 `mchose-linux_0.1.0_amd64.deb`（x86_64，由 GitHub Actions 在 Ubuntu 22.04 上构建），附带 `SHA256SUMS`。

### Changed

- 发布流水线收窄为单个 `ubuntu-22.04`（amd64）任务、只构建 `.deb`；`bundle.targets` 同步改为 `deb`；
- `actions/checkout` 升级到 v6，以支持 SHA-256 对象格式的仓库。

### Notes

- 仅只读设备枚举；不包含任何设备写入、固件升级或恢复出厂功能。
- 首次正式安装包仍待本机 `apt install` 验收；`.rpm`、AppImage、pacman/AUR 与 arm64 尚未验证。
